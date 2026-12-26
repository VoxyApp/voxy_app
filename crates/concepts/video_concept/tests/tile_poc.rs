use video_concept::consts::{
    MAX_DIRTY_RECTS, MAX_TILE_PAYLOAD, TILE_H, TILE_PACKED_420_BYTES, TILE_PIXELS,
    TILE_RAW_420_BYTES, TILE_W,
};
use video_concept::control::{
    AdaptiveController, EarlyAbortReason, FrameEncodeStats, PowerProfile, VideoEncoderConfig,
};
use video_concept::format::{TileMode, TileSubheader, VideoCodecId};
use video_concept::shadow::TileShadowBuffer;
use video_concept::tile::batch::{TileBatchError, TileBatchIter, TileBatchWriter};
use video_concept::tile::codec::{VoxyTileDecoder, VoxyTileEncoder};
use video_concept::tile::diff::{copy_bgra_padded, diff_bgra_frames};
use video_concept::tile::rects::coalesce_dirty_rects;
use video_concept::tile::ycocg::{
    bgr_to_ycocg, pack_y5co4cg4_420, unpack_y5co4cg4_420, ycocg_to_bgr,
};
use video_concept::tile::{RirCursor, TileDecodeError, TileDirtyMask, TileGrid, TileScratch};
use video_concept::types::{
    FrameId, MediaEpoch, Millis, Pixels, Stride, TileCoord, TileCount, TileIndex, TileX, TileY,
};

#[test]
fn subheader_32bit_roundtrip_all_modes_and_4k_bounds() {
    let modes = [
        TileMode::Sub444,
        TileMode::Sub420,
        TileMode::Raw420,
        TileMode::Packed420,
    ];
    for mode in modes {
        let orig = TileSubheader {
            frame_id: FrameId::new_masked(2047),
            epoch: MediaEpoch::new_masked(15),
            mode,
            coord: TileCoord {
                x: TileX::try_new(127).unwrap(),
                y: TileY::try_new(255).unwrap(),
            },
        };
        let bytes = orig.to_le_bytes();
        let decoded = TileSubheader::from_le_bytes(bytes);
        assert_eq!(orig, decoded);
    }
}

#[test]
fn ycocg_roundtrip_error_le_1_and_exact_grayscale() {
    for v in 0u8..=255 {
        let (y, co, cg) = bgr_to_ycocg(v, v, v);
        assert_eq!(ycocg_to_bgr(y, co, cg), (v, v, v));
    }
    for r in (0u8..=255).step_by(3) {
        for g in (0u8..=255).step_by(3) {
            for b in (0u8..=255).step_by(3) {
                let (y, co, cg) = bgr_to_ycocg(b, g, r);
                let (rb, rg, rr) = ycocg_to_bgr(y, co, cg);
                assert!(rb.abs_diff(b) <= 1);
                assert!(rg.abs_diff(g) <= 1);
                assert!(rr.abs_diff(r) <= 1);
            }
        }
    }
}

#[test]
fn packed420_accuracy_and_two_tiles_per_datagram() {
    let mut src = [128u8; TILE_RAW_420_BYTES];
    for i in 0..TILE_PIXELS {
        src[i] = (i & 0xFF) as u8;
    }

    let mut packed = [0u8; TILE_PACKED_420_BYTES];
    let mut restored = [0u8; TILE_RAW_420_BYTES];
    pack_y5co4cg4_420(&src, &mut packed);
    unpack_y5co4cg4_420(&packed, &mut restored);

    for i in 0..TILE_PIXELS {
        assert!(
            src[i].abs_diff(restored[i]) <= 4,
            "Y error > 4 at {i}: {} vs {}",
            src[i],
            restored[i]
        );
    }
    for i in TILE_PIXELS..TILE_RAW_420_BYTES {
        assert_eq!(restored[i], 128);
    }

    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::MobileBalanced);
    let mut packet = vec![0u8; cfg.max_datagram_payload()];
    let mut writer = TileBatchWriter::new(&mut packet);
    let sub = TileSubheader {
        frame_id: FrameId::new_masked(1),
        epoch: MediaEpoch::new_masked(1),
        mode: TileMode::Packed420,
        coord: TileCoord {
            x: TileX::new_masked(0),
            y: TileY::new_masked(0),
        },
    };
    assert!(writer.try_push(sub, &packed));
    assert!(writer.try_push(sub, &packed));
    assert_eq!(writer.tile_count(), 2);
}

#[test]
fn odd_and_4k_resolutions_padding_and_single_pixel_diff() {
    let cases = [
        (1366, 768),
        (1920, 1080),
        (2560, 1440),
        (3840, 2160),
        (854, 480),
    ];
    let mut mask = TileDirtyMask::new();

    for (w, h) in cases {
        let grid = TileGrid::from_dimensions(Pixels(w), Pixels(h)).unwrap();
        // На 2K и 4K вертикального паддинга для 32x16 нет.
        if h == 1440 || h == 2160 {
            assert_eq!(grid.padded_height.as_u16(), h);
        }

        let src_stride = Stride(w * 4);
        let dst_stride = Stride(grid.padded_width.as_u16() * 4);

        let mut src = vec![42u8; (w as usize) * (h as usize) * 4];
        let mut buf_a = vec![0u8; grid.padded_height.as_usize() * dst_stride.as_usize()];
        let mut buf_b = vec![0u8; grid.padded_height.as_usize() * dst_stride.as_usize()];

        copy_bgra_padded(
            &src,
            Pixels(w),
            Pixels(h),
            src_stride,
            &mut buf_a,
            dst_stride,
            grid,
        );
        copy_bgra_padded(
            &src,
            Pixels(w),
            Pixels(h),
            src_stride,
            &mut buf_b,
            dst_stride,
            grid,
        );

        diff_bgra_frames(&buf_a, &buf_b, dst_stride, grid, &mut mask);
        assert_eq!(mask.dirty_count().as_u16(), 0, "false diff on {w}x{h}");

        let last_px = ((h as usize - 1) * (w as usize) + (w as usize - 1)) * 4;
        src[last_px] ^= 0xFF;
        copy_bgra_padded(
            &src,
            Pixels(w),
            Pixels(h),
            src_stride,
            &mut buf_b,
            dst_stride,
            grid,
        );

        diff_bgra_frames(&buf_a, &buf_b, dst_stride, grid, &mut mask);
        assert_eq!(
            mask.dirty_count().as_u16(),
            1,
            "expected 1 dirty tile on {w}x{h}"
        );
        assert_eq!(
            mask.iter_dirty().next().unwrap().0,
            grid.total_tiles.as_u16() - 1
        );
    }
}

#[test]
fn finite_rir_idle_silence_and_full_convergence() {
    let grid = TileGrid::from_dimensions(Pixels(1920), Pixels(1080)).unwrap();
    let per_frame = TileCount(grid.total_tiles.as_u16().div_ceil(60));
    let mut rir = RirCursor::new();
    let mut seen = TileDirtyMask::new();

    // Изначально в покое -> 0 тайлов.
    assert!(rir.is_idle());
    assert_eq!(rir.mark_batch(grid, per_frame, true, &mut seen).as_u16(), 0);

    // После активности проходит ровно 1 полный цикл и снова замолкает.
    rir.on_activity(grid);
    for _ in 0..60 {
        rir.mark_batch(grid, per_frame, true, &mut seen);
    }
    assert_eq!(seen.dirty_count(), grid.total_tiles);
    assert!(rir.is_idle());
    assert_eq!(rir.mark_batch(grid, per_frame, true, &mut seen).as_u16(), 0);
}

#[test]
fn batch_roundtrip_and_malformed_safety() {
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let mut packet = vec![0u8; cfg.max_datagram_payload()];
    let mut writer = TileBatchWriter::new(&mut packet);

    let sub1 = TileSubheader {
        frame_id: FrameId::new_masked(10),
        epoch: MediaEpoch::new_masked(2),
        mode: TileMode::Sub444,
        coord: TileCoord {
            x: TileX::new_masked(1),
            y: TileY::new_masked(2),
        },
    };
    let sub2 = TileSubheader {
        frame_id: FrameId::new_masked(10),
        epoch: MediaEpoch::new_masked(2),
        mode: TileMode::Raw420,
        coord: TileCoord {
            x: TileX::new_masked(3),
            y: TileY::new_masked(4),
        },
    };

    assert!(writer.try_push(sub1, &[1, 2, 3, 4, 5]));
    assert!(writer.try_push(sub2, &[9u8; TILE_RAW_420_BYTES]));
    // Второй Raw420 (768 Б) в 1034 Б буфер уже не влезет.
    assert!(!writer.try_push(sub2, &[9u8; TILE_RAW_420_BYTES]));
    assert_eq!(writer.tile_count(), 2);

    let items: Vec<_> = TileBatchIter::new(writer.as_slice())
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].0, sub1);
    assert_eq!(items[0].1, &[1, 2, 3, 4, 5]);
    assert_eq!(items[1].0, sub2);
    assert_eq!(items[1].1.len(), TILE_RAW_420_BYTES);

    // Проверка обрезанного заголовка и обрезанного payload.
    assert!(matches!(
        TileBatchIter::new(&[0u8; 3]).next(),
        Some(Err(TileBatchError::TruncatedEntryHeader))
    ));
    assert!(matches!(
        TileBatchIter::new(&[0, 0, 0, 0, 10, 0, 1, 2]).next(),
        Some(Err(TileBatchError::TruncatedPayload {
            declared: 10,
            available: 2
        }))
    ));
}

#[test]
fn dirty_rect_coalescing_bounds_and_full_coverage() {
    let grid = TileGrid::from_dimensions(Pixels(1920), Pixels(1080)).unwrap();
    let mut mask = TileDirtyMask::new();

    // 1. Полный кадр -> ровно 1 прямоугольник.
    for i in 0..grid.total_tiles.as_u16() {
        mask.set(TileIndex(i));
    }
    let full = coalesce_dirty_rects(grid, &mask);
    assert_eq!(full.len(), 1);
    assert_eq!(full.as_slice()[0].width, grid.padded_width);
    assert_eq!(full.as_slice()[0].height, grid.padded_height);

    // 2. Разбросанные 100 тайлов -> <= MAX_DIRTY_RECTS и 100% покрытие каждого тайла.
    mask.clear();
    for i in (0..grid.total_tiles.as_u16()).step_by(41) {
        mask.set(TileIndex(i));
    }
    let scattered = coalesce_dirty_rects(grid, &mask);
    assert!(scattered.len() <= MAX_DIRTY_RECTS);
    assert!(!scattered.is_empty());

    for idx in mask.iter_dirty() {
        let coord = grid.index_to_coord(idx).unwrap();
        let px = coord.x.as_u8() as u16 * TILE_W as u16;
        let py = coord.y.as_u8() as u16 * TILE_H as u16;
        let covered = scattered.as_slice().iter().any(|r| {
            px >= r.x.as_u16()
                && py >= r.y.as_u16()
                && px + TILE_W as u16 <= r.x.as_u16() + r.width.as_u16()
                && py + TILE_H as u16 <= r.y.as_u16() + r.height.as_u16()
        });
        assert!(
            covered,
            "dirty tile ({px}, {py}) was not covered by DirtyRectList"
        );
    }
}

#[test]
fn white_noise_fits_mtu_and_adaptive_entropy_switches_to_hw() {
    let grid = TileGrid::from_dimensions(Pixels(320), Pixels(160)).unwrap();
    let stride = Stride(grid.padded_width.as_u16() * 4);
    let mut noise = vec![0u8; grid.padded_height.as_usize() * stride.as_usize()];
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    for chunk in noise.chunks_exact_mut(4) {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        chunk[0] = state as u8;
        chunk[1] = (state >> 8) as u8;
        chunk[2] = (state >> 16) as u8;
        chunk[3] = 255;
    }

    let mut enc_scratch = TileScratch::new_boxed();
    let mut dec_scratch = TileScratch::new_boxed();
    let epoch = MediaEpoch::new_masked(1);
    let mut shadow = TileShadowBuffer::new(grid, epoch).unwrap();
    let mut stats = FrameEncodeStats::new();

    for i in 0..grid.total_tiles.as_u16() {
        let coord = grid.index_to_coord(TileIndex(i)).unwrap();
        let enc = VoxyTileEncoder::encode_tile(
            &noise,
            stride,
            grid,
            coord,
            FrameId::new_masked(1),
            epoch,
            MAX_TILE_PAYLOAD,
            false,
            true,
            &mut enc_scratch,
        )
        .unwrap();

        assert_eq!(enc.subheader.mode, TileMode::Packed420);
        assert_eq!(enc.payload_len, TILE_PACKED_420_BYTES);
        stats.record_tile(enc.subheader.mode);
        VoxyTileDecoder::decode_tile(
            enc.subheader,
            &enc_scratch.compressed[..enc.payload_len],
            &mut shadow,
            &mut dec_scratch,
            0,
        )
        .unwrap();
    }

    assert!(shadow.is_full_for_switch());

    // На обоих мобильных профилях шум (100 тайлов >= 64) мгновенно переключает поток на H264Hw.
    for profile in [PowerProfile::MobileBalanced, PowerProfile::MobileEco] {
        let mut ctrl = AdaptiveController::new(VideoCodecId::VoxyTile, epoch);
        let switched = ctrl.evaluate(grid.total_tiles, stats, Millis(16), profile, true);
        assert_eq!(switched, Some(VideoCodecId::H264Hw));
    }

    // Негативная проверка декодера: чужая эпоха.
    let stale = TileSubheader {
        frame_id: FrameId::new_masked(1),
        epoch: epoch.next(),
        mode: TileMode::Raw420,
        coord: TileCoord {
            x: TileX::new_masked(0),
            y: TileY::new_masked(0),
        },
    };
    assert!(matches!(
        VoxyTileDecoder::decode_tile(
            stale,
            &[0u8; TILE_RAW_420_BYTES],
            &mut shadow,
            &mut dec_scratch,
            0,
        ),
        Err(TileDecodeError::EpochMismatch { .. })
    ));
}

#[test]
fn early_abort_triggers_mid_frame_and_skips_clean_ui() {
    let epoch = MediaEpoch::new_masked(1);
    let planned = TileCount(4080);

    // 1. Чистый 1080p UI (422 КБ, 0% энтропии) не прерывается ни на одном профиле.
    let ui_stats = FrameEncodeStats {
        dirty_tiles: planned,
        sub444_tiles: planned,
        wire_bytes: 422 * 1024,
        ..FrameEncodeStats::new()
    };
    for profile in [
        PowerProfile::Desktop,
        PowerProfile::MobileBalanced,
        PowerProfile::MobileEco,
    ] {
        let ctrl = AdaptiveController::new(VideoCodecId::VoxyTile, epoch);
        assert_eq!(
            ctrl.check_early_abort(planned, ui_stats, profile, true),
            None
        );
    }

    // 2. Desktop (порог 25%): 1019 Raw420 из 4080 -> ещё нет; 1020 -> гарантированный прерыв.
    let mut ctrl = AdaptiveController::new(VideoCodecId::VoxyTile, epoch);
    let mut stats = FrameEncodeStats::new();
    for _ in 0..1019 {
        stats.record_tile(TileMode::Raw420);
    }
    assert_eq!(
        ctrl.check_early_abort(planned, stats, PowerProfile::Desktop, true),
        None
    );

    stats.record_tile(TileMode::Raw420);
    assert_eq!(
        ctrl.check_early_abort(planned, stats, PowerProfile::Desktop, true),
        Some(EarlyAbortReason::HighEntropy)
    );
    // При hw_available == false прерыв не срабатывает.
    assert_eq!(
        ctrl.check_early_abort(planned, stats, PowerProfile::Desktop, false),
        None
    );

    assert_eq!(ctrl.abort_to_hw(), VideoCodecId::H264Hw);
    assert_eq!(ctrl.epoch, epoch.next());

    // 3. Превышение потолка wire_bytes на MobileEco (768 КБ) при 0% несжимаемых тайлов.
    let eco_ctrl = AdaptiveController::new(VideoCodecId::VoxyTile, epoch);
    let heavy_420 = FrameEncodeStats {
        dirty_tiles: TileCount(1200),
        sub420_tiles: TileCount(1200),
        wire_bytes: 768 * 1024,
        ..FrameEncodeStats::new()
    };
    assert_eq!(
        eco_ctrl.check_early_abort(planned, heavy_420, PowerProfile::MobileEco, true),
        Some(EarlyAbortReason::WireBudgetExceeded)
    );
}
