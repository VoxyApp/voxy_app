use crate::tile::session::SessionDecodeError;
use lib_protocol::bytes::BytesMut;

use super::*;
use crate::control::{PowerProfile, VideoEncoderConfig};
use crate::format::VideoCodecId;
use crate::shadow::{TILE_STALE_TIMEOUT_MS, TileShadowBuffer};
use crate::tile::TileGrid;
use crate::types::{FrameId, FrameRef, MediaEpoch, Millis, Pixels, Stride, TileIndex};

fn make_frame(w: usize, h: usize, scroll_px: usize) -> Vec<u8> {
    let mut bgra = vec![0u8; w * h * 4];
    for y in 0..h {
        let sy = (y + scroll_px) % h;
        let row_seed = (sy as u32).wrapping_mul(2654435761);
        for x in 0..w {
            let off = (y * w + x) * 4;
            let v = ((row_seed ^ (x as u32).wrapping_mul(37)) >> 24) as u8;
            bgra[off..off + 4].copy_from_slice(&[v, v.wrapping_add(40), v.wrapping_add(80), 255]);
        }
    }
    bgra
}

fn make_solid_frame(w: usize, h: usize, bgr: [u8; 3]) -> Vec<u8> {
    let mut bgra = vec![0u8; w * h * 4];
    for px in bgra.chunks_exact_mut(4) {
        px[0] = bgr[0];
        px[1] = bgr[1];
        px[2] = bgr[2];
        px[3] = 255;
    }
    bgra
}

fn encode_and_decode(
    enc: &mut TileEncoderSession,
    dec: &mut TileDecoderSession,
    shadow: &mut TileShadowBuffer,
    frame: FrameRef<'_>,
    cfg: &VideoEncoderConfig,
    opts: EncodeOptions,
    now_ms: u64,
) -> FrameReport {
    let mut buf = BytesMut::new();
    let rep = enc
        .encode_frame(frame, cfg, opts, &mut buf, |_| {})
        .unwrap();
    if !buf.is_empty() {
        dec.decode_frame_at(&buf, shadow, now_ms).unwrap();
    }
    rep
}

fn encode_scroll_frame(
    enc: &mut TileEncoderSession,
    cfg: &VideoEncoderConfig,
    scroll: usize,
    force_keyframe: bool,
) -> Vec<u8> {
    let opts = EncodeOptions {
        dt: Millis(16),
        hw_available: false,
        force_420: false,
        enable_rir: true,
        enable_copy_rect: true,
        force_keyframe,
        max_frame_wire_bytes: None,
    };
    let mut buf = BytesMut::new();
    let frame = make_frame(640, 480, scroll);
    enc.encode_frame(FrameRef::dense(&frame, 640), cfg, opts, &mut buf, |_| {})
        .expect("encode");
    buf.to_vec()
}

#[test]
fn big_change_uses_half_res_strips_and_refines() {
    let (w, h) = (320u16, 240u16);
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let epoch = MediaEpoch::new_masked(1);
    let mut enc = TileEncoderSession::new(w, h, epoch, &cfg).unwrap();
    enc.set_motion_quality(5);
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), epoch).unwrap();

    let frame_a = make_solid_frame(w as usize, h as usize, [30, 40, 50]);
    let frame_b = make_frame(w as usize, h as usize, 13);

    let opts = EncodeOptions {
        dt: Millis(16),
        hw_available: false,
        force_420: false,
        enable_rir: true,
        enable_copy_rect: false,
        force_keyframe: false,
        max_frame_wire_bytes: Some(12 * 1024),
    };

    // 1. Базовый кадр A
    encode_and_decode(
        &mut enc,
        &mut dec,
        &mut shadow,
        FrameRef::dense(&frame_a, w),
        &cfg,
        opts,
        0,
    );

    // 2. Резкая смена всего экрана на B -> уходит в half-res полосы
    let rep = encode_and_decode(
        &mut enc,
        &mut dec,
        &mut shadow,
        FrameRef::dense(&frame_b, w),
        &cfg,
        opts,
        16,
    );
    assert!(!rep.skipped);
    assert!(shadow.is_full_for_switch());

    // 3. Дальше экран B статичен -> повторы досылают точную картинку
    for tick in 2..120u64 {
        encode_and_decode(
            &mut enc,
            &mut dec,
            &mut shadow,
            FrameRef::dense(&frame_b, w),
            &cfg,
            opts,
            tick * 16,
        );
    }
    let mut decoded = vec![0u8; enc.grid().padded_height.as_usize() * enc.dst_stride().as_usize()];
    shadow.to_bgra8(&mut decoded, enc.dst_stride().as_usize());
    let wrong = (0..(w as usize * h as usize))
        .filter(|&i| {
            let y = i / w as usize;
            let x = i % w as usize;
            let off = y * enc.dst_stride().as_usize() + x * 4;
            decoded[off].abs_diff(frame_b[i * 4]) > 2
        })
        .count();
    assert_eq!(wrong, 0, "half-res frame was not refined after stop");
}

#[test]
fn roundtrip_scroll_and_duplicate_frame() {
    let (w, h) = (640u16, 480u16);
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let epoch = MediaEpoch::new_masked(1);
    let mut enc = TileEncoderSession::new(w, h, epoch, &cfg).unwrap();
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), epoch).unwrap();
    let mut buf = BytesMut::new();

    let f0 = make_frame(w as usize, h as usize, 0);
    let opts = EncodeOptions {
        dt: Millis(16),
        hw_available: false,
        force_420: false,
        enable_rir: false,
        enable_copy_rect: true,
        force_keyframe: true,
        max_frame_wire_bytes: None,
    };
    enc.encode_frame(FrameRef::dense(&f0, w), &cfg, opts, &mut buf, |_| {})
        .unwrap();
    dec.decode_frame_at(&buf, &mut shadow, 0).unwrap();
    assert!(shadow.is_full_for_switch());

    let f1 = make_frame(w as usize, h as usize, 32);
    let rep = enc
        .encode_frame(
            FrameRef::dense(&f1, w),
            &cfg,
            EncodeOptions {
                force_keyframe: false,
                ..opts
            },
            &mut buf,
            |_| {},
        )
        .unwrap();
    assert!(rep.copy_moves > 0);

    dec.decode_frame_at(&buf, &mut shadow, 16).unwrap();
    // Повторная доставка того же кадра безопасна (CopyRect игнорируется).
    dec.decode_frame_at(&buf, &mut shadow, 16).unwrap();
}

#[test]
fn codec_switch_returns_with_full_frame() {
    let (w, h) = (320u16, 240u16);
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::MobileEco);
    let epoch = MediaEpoch::new_masked(1);
    let mut enc = TileEncoderSession::new(w, h, epoch, &cfg).unwrap();
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), epoch).unwrap();
    let mut buf = BytesMut::new();

    let frame_a = make_solid_frame(w as usize, h as usize, [40, 80, 120]);
    // Настоящий шум: полосы из make_frame хорошо сжимаются и идут как "текст".
    let mut seed = 7u32;
    let frame_noise: Vec<u8> = (0..w as usize * h as usize)
        .flat_map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            [seed as u8, (seed >> 8) as u8, (seed >> 16) as u8, 255]
        })
        .collect();
    let frame_b = make_solid_frame(w as usize, h as usize, [200, 150, 50]);

    let base_opts = EncodeOptions {
        dt: Millis(250),
        hw_available: true,
        force_420: false,
        enable_rir: false,
        enable_copy_rect: false,
        force_keyframe: false,
        max_frame_wire_bytes: None,
    };

    // 1. Экран A в VoxyTile
    encode_and_decode(
        &mut enc,
        &mut dec,
        &mut shadow,
        FrameRef::dense(&frame_a, w),
        &cfg,
        base_opts,
        0,
    );
    assert_eq!(enc.active_codec(), VideoCodecId::VoxyTile);

    // 2. Шумный кадр -> уход в H264Hw
    enc.encode_frame(
        FrameRef::dense(&frame_noise, w),
        &cfg,
        base_opts,
        &mut buf,
        |_| {},
    )
    .unwrap();
    assert_eq!(enc.active_codec(), VideoCodecId::H264Hw);

    // 3. Экран меняется на B и замирает -> возврат в VoxyTile
    let mut returned = false;
    for step in 0..30 {
        let rep = encode_and_decode(
            &mut enc,
            &mut dec,
            &mut shadow,
            FrameRef::dense(&frame_b, w),
            &cfg,
            base_opts,
            1000 + step * 250,
        );
        if rep.active_codec == VideoCodecId::VoxyTile && !rep.hw_bypassed {
            assert!(rep.is_keyframe);
            returned = true;
            break;
        }
    }
    assert!(returned);
    assert!(shadow.is_full_for_switch());

    let mut decoded = vec![0u8; enc.grid().padded_height.as_usize() * enc.dst_stride().as_usize()];
    shadow.to_bgra8(&mut decoded, enc.dst_stride().as_usize());
    assert!(decoded[0].abs_diff(frame_b[0]) <= 2);
    assert!(decoded[1].abs_diff(frame_b[1]) <= 2);
    assert!(decoded[2].abs_diff(frame_b[2]) <= 2);
}

#[test]
fn frame_id_rejects_stale_and_handles_wrap() {
    let grid = TileGrid::from_dimensions(Pixels(64), Pixels(32)).unwrap();
    let mut shadow = TileShadowBuffer::new(grid, MediaEpoch::new_masked(1)).unwrap();
    let idx = TileIndex(0);

    // Кадр 6 пришёл раньше кадра 5 -> 5 отклоняется.
    assert!(shadow.should_accept_tile(idx, FrameId::new_masked(6), 100));
    shadow.mark_updated(idx, FrameId::new_masked(6), 100);
    assert!(!shadow.should_accept_tile(idx, FrameId::new_masked(5), 110));
    assert!(shadow.should_accept_tile(idx, FrameId::new_masked(6), 110)); // дубликат ок

    // Переход 2047 -> 0 (11 бит).
    shadow.mark_updated(idx, FrameId::new_masked(2047), 200);
    assert!(shadow.should_accept_tile(idx, FrameId::new_masked(0), 210));

    // Долгая тишина >= 8 с разрешает любой frame_id.
    assert!(shadow.should_accept_tile(idx, FrameId::new_masked(1500), 200 + TILE_STALE_TIMEOUT_MS));
}

#[test]
fn rir_does_not_trigger_hw_switch() {
    let (w, h) = (320u16, 240u16);
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::MobileEco);
    let epoch = MediaEpoch::new_masked(1);
    let mut enc = TileEncoderSession::new(w, h, epoch, &cfg).unwrap();
    let mut buf = BytesMut::new();

    let noise = make_frame(w as usize, h as usize, 0);
    // Первый кадр без HW (загрузили картинку)
    enc.encode_frame(
        FrameRef::dense(&noise, w),
        &cfg,
        EncodeOptions {
            dt: Millis(16),
            hw_available: false,
            force_420: false,
            enable_rir: true,
            enable_copy_rect: false,
            force_keyframe: true,
            max_frame_wire_bytes: None,
        },
        &mut buf,
        |_| {},
    )
    .unwrap();

    // Статичный кадр с включённым RIR и hw_available = true не должен уводить в H264Hw.
    for _ in 0..10 {
        let rep = enc
            .encode_frame(
                FrameRef::dense(&noise, w),
                &cfg,
                EncodeOptions {
                    dt: Millis(16),
                    hw_available: true,
                    force_420: false,
                    enable_rir: true,
                    enable_copy_rect: false,
                    force_keyframe: false,
                    max_frame_wire_bytes: None,
                },
                &mut buf,
                |_| {},
            )
            .unwrap();
        assert_eq!(rep.active_codec, VideoCodecId::VoxyTile);
    }
}

#[test]
fn frames_are_atomic_and_budget_skips_whole_frames() {
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let mut enc = TileEncoderSession::new(640, 480, MediaEpoch::default(), &cfg).expect("enc");
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), MediaEpoch::default()).expect("shadow");
    let (mut sent, mut skipped) = (0, 0);
    for tick in 0..400usize {
        let frame = make_frame(640, 480, tick.min(300) * 11 % 480);
        let opts = EncodeOptions {
            dt: Millis(16),
            hw_available: false,
            force_420: false,
            enable_rir: true,
            enable_copy_rect: true,
            force_keyframe: false,
            max_frame_wire_bytes: Some(2 * 1024),
        };
        let rep = encode_and_decode(
            &mut enc,
            &mut dec,
            &mut shadow,
            FrameRef::dense(&frame, 640),
            &cfg,
            opts,
            tick as u64 * 16,
        );
        assert_eq!(rep.pending_remaining, 0, "frame was cut at tick {tick}");
        if rep.skipped {
            skipped += 1;
        } else {
            sent += 1;
        }
    }
    assert!(sent > 0 && skipped > 0);
    assert!(shadow.is_full_for_switch());
}

#[test]
fn nack_recovers_lost_tiles() {
    let (w, h) = (320u16, 240u16);
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let epoch = MediaEpoch::new_masked(1);
    let mut enc = TileEncoderSession::new(w, h, epoch, &cfg).unwrap();
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), epoch).unwrap();
    let mut buf = BytesMut::new();

    let frame = make_frame(w as usize, h as usize, 0);
    let opts = EncodeOptions {
        dt: Millis(16),
        hw_available: false,
        force_420: false,
        enable_rir: false,
        enable_copy_rect: false,
        force_keyframe: true,
        max_frame_wire_bytes: None,
    };

    // Первый кадр «потерялся» — не передаём его в декодер.
    enc.encode_frame(FrameRef::dense(&frame, w), &cfg, opts, &mut buf, |_| {})
        .unwrap();
    assert!(!shadow.is_full_for_switch());

    // Собираем недостающие тайлы и запрашиваем точечный ретрансмит (NACK).
    let mut missing = vec![TileIndex(0); enc.grid().total_tiles.as_usize()];
    let n = shadow.collect_missing_tiles(&mut missing);
    assert!(n > 0);
    enc.request_retransmit(&missing[..n]);

    // Следующий кадр статичный и без RIR — уедут только запрошенные тайлы.
    encode_and_decode(
        &mut enc,
        &mut dec,
        &mut shadow,
        FrameRef::dense(&frame, w),
        &cfg,
        EncodeOptions {
            force_keyframe: false,
            ..opts
        },
        16,
    );
    assert!(shadow.is_full_for_switch());
}

#[test]
fn lost_scroll_frame_does_not_stall_decoder() {
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let mut enc = TileEncoderSession::new(640, 480, MediaEpoch::default(), &cfg).expect("enc");
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), MediaEpoch::default()).expect("shadow");
    for scroll in [0, 11] {
        let f = encode_scroll_frame(&mut enc, &cfg, scroll, false);
        dec.decode_frame(&f, &mut shadow).expect("decode");
    }
    let _lost = encode_scroll_frame(&mut enc, &cfg, 22, false);
    let f33 = encode_scroll_frame(&mut enc, &cfg, 33, false);
    dec.decode_frame(&f33, &mut shadow)
        .expect("decode after gap");
    let refresh = dec.take_refresh().expect("refresh requested");
    assert!(dec.take_refresh().is_none());
    enc.request_retransmit_mask(&refresh);
    assert!(enc.pending_count() > 0);
}

#[test]
fn late_frame_of_old_epoch_is_dropped() {
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let mut enc = TileEncoderSession::new(640, 480, MediaEpoch::default(), &cfg).expect("enc");
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), MediaEpoch::default()).expect("shadow");
    let old = encode_scroll_frame(&mut enc, &cfg, 0, false);
    dec.decode_frame(&old, &mut shadow).expect("decode");
    let newer = encode_scroll_frame(&mut enc, &cfg, 0, true);
    dec.decode_frame(&newer, &mut shadow).expect("decode");

    let epoch = shadow.active_epoch();
    let res = dec.decode_frame(&old, &mut shadow).expect("decode stale");
    assert!(res.stale_epoch);
    assert_eq!(res.decoded_tiles, 0);
    assert_eq!(shadow.active_epoch(), epoch);
    assert!(shadow.is_full_for_switch());
}

#[test]
fn exact_tiles_are_not_repeated() {
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let mut enc = TileEncoderSession::new(640, 480, MediaEpoch::default(), &cfg).expect("enc");
    let _key = encode_scroll_frame(&mut enc, &cfg, 0, false);
    // Всё ушло точно с первого раза: на статике сразу тишина.
    let sent: Vec<usize> = (0..125)
        .map(|_| encode_scroll_frame(&mut enc, &cfg, 0, false).len())
        .collect();
    assert!(sent.iter().all(|&n| n == 0));
    assert!(!enc.has_backlog());
}

#[test]
fn scroll_strips_keep_shadow_exact_on_odd_width() {
    let (w, h) = (366usize, 250usize);
    let mut v = 5u32;
    let base: Vec<u8> = (0..w * h)
        .flat_map(|_| {
            v ^= v << 13;
            v ^= v >> 17;
            v ^= v << 5;
            let g = v as u8;
            [g, g, g, 255]
        })
        .collect();
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let mut enc =
        TileEncoderSession::new(w as u16, h as u16, MediaEpoch::default(), &cfg).expect("enc");
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), MediaEpoch::default()).expect("shadow");
    let mut frame = base;
    for tick in 0..40u64 {
        let opts = EncodeOptions {
            dt: Millis(16),
            hw_available: false,
            force_420: false,
            enable_rir: false,
            enable_copy_rect: true,
            force_keyframe: false,
            max_frame_wire_bytes: None,
        };
        encode_and_decode(
            &mut enc,
            &mut dec,
            &mut shadow,
            FrameRef::dense(&frame, w as u16),
            &cfg,
            opts,
            tick * 16,
        );
        let stride = shadow.stride_bytes();
        for y in 0..h {
            for x in 0..w {
                assert_eq!(
                    shadow.y_plane[y * stride + x],
                    frame[(y * w + x) * 4],
                    "tick {tick} at {x},{y}"
                );
            }
        }
        frame.rotate_left(if tick < 30 { 11 } else { 5 } * w * 4);
    }
}

#[test]
fn coarse_scroll_is_refined_after_stop() {
    let (w, h) = (320usize, 240usize);
    let mut v = 5u32;
    let base: Vec<u8> = (0..w * h)
        .flat_map(|_| {
            v ^= v << 13;
            v ^= v >> 17;
            v ^= v << 5;
            let g = v as u8;
            [g, g, g, 255]
        })
        .collect();
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let mut enc =
        TileEncoderSession::new(w as u16, h as u16, MediaEpoch::default(), &cfg).expect("enc");
    enc.set_motion_quality(5);
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), MediaEpoch::default()).expect("shadow");
    let mut frame = base;
    let mut worst_while_moving = 0;
    for tick in 0..100u64 {
        let opts = EncodeOptions {
            dt: Millis(16),
            hw_available: false,
            force_420: false,
            enable_rir: true,
            enable_copy_rect: true,
            force_keyframe: false,
            max_frame_wire_bytes: None,
        };
        encode_and_decode(
            &mut enc,
            &mut dec,
            &mut shadow,
            FrameRef::dense(&frame, w as u16),
            &cfg,
            opts,
            tick * 16,
        );
        let stride = shadow.stride_bytes();
        let wrong = (0..w * h)
            .filter(|&i| shadow.y_plane[i / w * stride + i % w] != frame[i * 4])
            .count();
        if tick < 20 {
            worst_while_moving = worst_while_moving.max(wrong);
            frame.rotate_left(11 * w * 4);
        } else if tick == 99 {
            assert_eq!(wrong, 0, "not refined after stop");
        }
    }
    assert!(worst_while_moving > 0, "coarse mode was not used");
}

fn limited(limit: u32) -> EncodeOptions {
    EncodeOptions {
        dt: Millis(16),
        hw_available: false,
        force_420: false,
        enable_rir: true,
        enable_copy_rect: true,
        force_keyframe: false,
        max_frame_wire_bytes: Some(limit),
    }
}

/// Разреженный серый "текст" (сжимается хорошо) или шум ("картинка").
fn gray_frame(w: usize, h: usize, noise: bool) -> Vec<u8> {
    let mut v = 5u32;
    (0..w * h)
        .flat_map(|i| {
            v ^= v << 13;
            v ^= v >> 17;
            v ^= v << 5;
            let g = if noise {
                v as u8
            } else if (i / w) % 20 < 12 && v % 23 == 0 {
                200
            } else {
                30
            };
            [g, g, g, 255]
        })
        .collect()
}

fn wrong_from_row(shadow: &TileShadowBuffer, frame: &[u8], w: usize, from: usize) -> usize {
    let stride = shadow.stride_bytes();
    (from * w..frame.len() / 4)
        .filter(|&i| shadow.y_plane[i / w * stride + i % w] != frame[i * 4])
        .count()
}

#[test]
fn static_area_is_refined_while_video_keeps_moving() {
    let (w, h) = (640usize, 360usize);
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let mut enc =
        TileEncoderSession::new(w as u16, h as u16, MediaEpoch::default(), &cfg).expect("enc");
    enc.set_motion_quality(5);
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), MediaEpoch::default()).expect("shadow");
    let mut frame = gray_frame(w, h, true);
    for tick in 0..2500usize {
        for y in 0..96 {
            for x in 0..320 {
                let g = (x + y * 3 + tick * 17) as u8;
                frame[(y * w + x) * 4..][..3].fill(g);
            }
        }
        encode_and_decode(
            &mut enc,
            &mut dec,
            &mut shadow,
            FrameRef::dense(&frame, w as u16),
            &cfg,
            limited(6 * 1024),
            tick as u64 * 16,
        );
    }
    assert_eq!(wrong_from_row(&shadow, &frame, w, 96), 0);
}

#[test]
fn text_stays_sharp_while_scrolling_on_narrow_channel() {
    let (w, h) = (640usize, 480usize);
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let mut enc =
        TileEncoderSession::new(w as u16, h as u16, MediaEpoch::default(), &cfg).expect("enc");
    enc.set_motion_quality(5);
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), MediaEpoch::default()).expect("shadow");
    let mut frame = gray_frame(w, h, false);
    let mut scrolled = 0;
    for tick in 0..900u64 {
        let moving = tick >= 700;
        if moving {
            frame.rotate_left(11 * w * 4);
        }
        let rep = encode_and_decode(
            &mut enc,
            &mut dec,
            &mut shadow,
            FrameRef::dense(&frame, w as u16),
            &cfg,
            limited(2 * 1024),
            tick * 16,
        );
        if moving && !rep.skipped {
            scrolled += 1;
            assert_eq!(wrong_from_row(&shadow, &frame, w, 0), 0, "tick {tick}");
        }
    }
    assert!(scrolled > 0);
}

#[test]
fn half_res_keyframe_fills_non_aligned_height() {
    let (w, h) = (320usize, 250usize);
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let mut enc =
        TileEncoderSession::new(w as u16, h as u16, MediaEpoch::default(), &cfg).expect("enc");
    enc.set_motion_quality(5);
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), MediaEpoch::default()).expect("shadow");
    let frame = gray_frame(w, h, true);
    encode_and_decode(
        &mut enc,
        &mut dec,
        &mut shadow,
        FrameRef::dense(&frame, w as u16),
        &cfg,
        limited(2 * 1024),
        0,
    );
    assert!(shadow.is_full_for_switch());
}

#[test]
fn non_dense_stride_ignores_row_padding() {
    let (w, h) = (366usize, 250usize);
    let stride = w * 4 + 64; // выравнивание строки с мусором в хвосте
    let mut padded = vec![0xAAu8; h * stride];
    let dense = make_frame(w, h, 0);
    for y in 0..h {
        padded[y * stride..y * stride + w * 4].copy_from_slice(&dense[y * w * 4..(y + 1) * w * 4]);
    }

    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let epoch = MediaEpoch::new_masked(1);
    let opts = EncodeOptions {
        dt: Millis(16),
        hw_available: false,
        force_420: false,
        enable_rir: false,
        enable_copy_rect: false,
        force_keyframe: true,
        max_frame_wire_bytes: None,
    };

    let decode_with = |frame: FrameRef<'_>| {
        let mut enc = TileEncoderSession::new(w as u16, h as u16, epoch, &cfg).unwrap();
        let mut dec = TileDecoderSession::new();
        let mut shadow = TileShadowBuffer::new(enc.grid(), epoch).unwrap();
        encode_and_decode(&mut enc, &mut dec, &mut shadow, frame, &cfg, opts, 0);
        let mut out = vec![0u8; enc.grid().padded_height.as_usize() * enc.dst_stride().as_usize()];
        shadow.to_bgra8(&mut out, enc.dst_stride().as_usize());
        out
    };

    let decoded_dense = decode_with(FrameRef::dense(&dense, w as u16));
    let decoded_padded = decode_with(FrameRef::new(&padded, Stride(stride as u16)));
    if let Some((i, (a, b))) = decoded_padded
        .iter()
        .zip(&decoded_dense)
        .enumerate()
        .find(|(_, (a, b))| a != b)
    {
        panic!("decoded mismatch at byte {i}: padded={a}, dense={b}");
    }
    assert_eq!(decoded_padded.len(), decoded_dense.len());
}

#[test]
fn motion_y_bits_5_refines_to_444_after_stop() {
    let (w, h) = (320u16, 240u16);
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let epoch = MediaEpoch::new_masked(1);
    let mut enc = TileEncoderSession::new(w, h, epoch, &cfg).expect("enc");
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), epoch).expect("shadow");

    enc.set_motion_quality(5);

    let base_opts = EncodeOptions {
        dt: Millis(16),
        hw_available: false,
        force_420: false,
        enable_rir: true,
        enable_copy_rect: true,
        force_keyframe: true,
        max_frame_wire_bytes: Some(4 * 1024),
    };

    let mut now_ms = 0u64;
    let f0 = make_frame(w as usize, h as usize, 0);
    encode_and_decode(
        &mut enc,
        &mut dec,
        &mut shadow,
        FrameRef::dense(&f0, w),
        &cfg,
        base_opts,
        now_ms,
    );

    let scroll_opts = EncodeOptions {
        force_keyframe: false,
        ..base_opts
    };

    // 1. Движение/скролл с огрублением и лимитом бюджета.
    let mut last_frame = f0;
    for step in 1..=25u64 {
        now_ms = step * 16;
        let scroll = (step as usize * 11) % (h as usize);
        last_frame = make_frame(w as usize, h as usize, scroll);
        encode_and_decode(
            &mut enc,
            &mut dec,
            &mut shadow,
            FrameRef::dense(&last_frame, w),
            &cfg,
            scroll_opts,
            now_ms,
        );
    }

    let expected_y = |b: u8, g: u8, r: u8| -> u8 { crate::tile::ycocg::bgr_to_ycocg(b, g, r).0 };
    let count_wrong_y = |shadow: &TileShadowBuffer, frame: &[u8]| -> usize {
        let stride = shadow.stride_bytes();
        (0..usize::from(w) * usize::from(h))
            .filter(|&i| {
                let x = i % usize::from(w);
                let y = i / usize::from(w);
                let p = &frame[i * 4..i * 4 + 3];
                shadow.y_plane[y * stride + x] != expected_y(p[0], p[1], p[2])
            })
            .count()
    };

    // 2. Остановка и статика: ждём доводку полос/тайлов до 4:4:4.
    let mut wrong_y = usize::MAX;
    let mut non_444 = usize::MAX;
    for tick in 1..=180u64 {
        now_ms += 16;
        encode_and_decode(
            &mut enc,
            &mut dec,
            &mut shadow,
            FrameRef::dense(&last_frame, w),
            &cfg,
            scroll_opts,
            now_ms,
        );

        wrong_y = count_wrong_y(&shadow, &last_frame);
        non_444 = enc
            .tile_modes()
            .iter()
            .filter(|&&m| m != crate::format::TileMode::Sub444)
            .count();

        if wrong_y == 0 && non_444 == 0 {
            break;
        }
        if tick == 180 {
            panic!(
                "static refinement did not finish in time: wrong_y={wrong_y}, non_444={non_444}, codec={:?}",
                enc.active_codec()
            );
        }
    }

    assert_eq!(wrong_y, 0, "y_plane mismatch after stop");
    assert_eq!(
        non_444, 0,
        "expected all tiles to return to Sub444 after static refinement"
    );
}

#[test]
fn colored_noise_is_exact_in_all_planes_after_stop() {
    let (w, h) = (320usize, 240usize);
    let mut v = 3u32;
    let frame: Vec<u8> = (0..w * h)
        .flat_map(|_| {
            v ^= v << 13;
            v ^= v >> 17;
            v ^= v << 5;
            [v as u8, (v >> 8) as u8, (v >> 16) as u8, 255]
        })
        .collect();
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let epoch = MediaEpoch::default();
    let mut enc = TileEncoderSession::new(320, 240, epoch, &cfg).expect("enc");
    enc.set_motion_quality(5);
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), epoch).expect("shadow");
    let mut out = lib_protocol::bytes::BytesMut::new();
    for tick in 0..400u64 {
        let opts = EncodeOptions {
            dt: Millis(17),
            hw_available: false,
            force_420: false,
            enable_rir: true,
            enable_copy_rect: true,
            force_keyframe: false,
            max_frame_wire_bytes: Some(30_000),
        };
        enc.encode_frame(FrameRef::dense(&frame, 320), &cfg, opts, &mut out, |_| {})
            .expect("encode");
        if !out.is_empty() {
            dec.decode_frame_at(&out, &mut shadow, tick * 17)
                .expect("decode");
        }
    }
    assert!(!enc.has_backlog());
    let stride = shadow.stride_bytes();
    for (i, px) in frame.chunks_exact(4).enumerate() {
        let want = crate::tile::ycocg::bgr_to_ycocg(px[0], px[1], px[2]);
        let at = i / w * stride + i % w;
        let got = (shadow.y_plane[at], shadow.co_plane[at], shadow.cg_plane[at]);
        assert_eq!(got, want, "pixel {i}");
    }
}

#[test]
fn decoder_rejects_other_resolution_without_touching_shadow() {
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let epoch = MediaEpoch::default();
    let mut enc = TileEncoderSession::new(320, 240, epoch, &cfg).expect("enc");
    let frame = vec![200u8; 320 * 240 * 4];
    let opts = EncodeOptions {
        dt: Millis(17),
        hw_available: false,
        force_420: false,
        enable_rir: true,
        enable_copy_rect: true,
        force_keyframe: true,
        max_frame_wire_bytes: None,
    };
    let mut out = lib_protocol::bytes::BytesMut::new();
    enc.encode_frame(FrameRef::dense(&frame, 320), &cfg, opts, &mut out, |_| {})
        .expect("encode");

    let mut dec = TileDecoderSession::new();
    let grid = TileEncoderSession::new(640, 480, epoch, &cfg)
        .expect("other")
        .grid();
    let mut shadow = TileShadowBuffer::new(grid, epoch).expect("shadow");
    assert_eq!(
        dec.decode_frame_at(&out, &mut shadow, 0),
        Err(SessionDecodeError::ResolutionMismatch {
            width: 320,
            height: 240
        })
    );
    assert_eq!(shadow.active_epoch(), epoch);
    assert!(shadow.y_plane.iter().all(|&y| y == shadow.y_plane[0]));
}

/// Верхняя половина "картинка" (шум), нижняя "текст". После полной смены экрана на узком
/// канале сначала уходит всё грубо, затем уточняется весь текст и только потом картинка,
/// начиная от курсора.
#[test]
fn text_is_exact_first_and_pictures_refine_from_cursor() {
    let (w, h) = (640usize, 320usize);
    let mut v = 9u32;
    let frame: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            v ^= v << 13;
            v ^= v >> 17;
            v ^= v << 5;
            if i / w < h / 2 {
                [v as u8, (v >> 8) as u8, (v >> 16) as u8, 255]
            } else if v % 11 == 0 {
                [220, 180, 90, 255]
            } else {
                [30, 30, 30, 255]
            }
        })
        .collect();
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let epoch = MediaEpoch::default();
    let mut enc = TileEncoderSession::new(640, 320, epoch, &cfg).expect("enc");
    enc.set_motion_quality(5);
    enc.set_cursor(Some((620, 10)));
    // Здесь проверяется порядок без горячей зоны: весь текст раньше картинок.
    enc.set_hot_radius(0);
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), epoch).expect("shadow");
    let mut out = lib_protocol::bytes::BytesMut::new();

    let wrong = |shadow: &TileShadowBuffer,
                 xs: std::ops::Range<usize>,
                 ys: std::ops::Range<usize>| {
        let stride = shadow.stride_bytes();
        ys.flat_map(|y| xs.clone().map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let p = (y * w + x) * 4;
                let want = crate::tile::ycocg::bgr_to_ycocg(frame[p], frame[p + 1], frame[p + 2]);
                let at = y * stride + x;
                (shadow.y_plane[at], shadow.co_plane[at], shadow.cg_plane[at]) != want
            })
            .count()
    };

    let (mut text_done, mut checked_order) = (false, false);
    for tick in 0..900u64 {
        let opts = EncodeOptions {
            dt: Millis(17),
            hw_available: false,
            force_420: false,
            enable_rir: true,
            enable_copy_rect: true,
            force_keyframe: false,
            max_frame_wire_bytes: Some(12_000),
        };
        enc.encode_frame(FrameRef::dense(&frame, 640), &cfg, opts, &mut out, |_| {})
            .expect("encode");
        if out.is_empty() {
            continue;
        }
        dec.decode_frame_at(&out, &mut shadow, tick * 17)
            .expect("decode");
        if tick == 0 {
            assert!(wrong(&shadow, 0..w, 0..h / 2) > 0, "picture starts coarse");
        }
        if !text_done && wrong(&shadow, 0..w, h / 2..h) == 0 {
            text_done = true;
            assert!(
                wrong(&shadow, 0..w, 0..h / 2) > w * h / 4,
                "text must be refined before pictures"
            );
        }
        if !checked_order && wrong(&shadow, 576..640, 0..32) == 0 {
            checked_order = true;
            assert!(text_done);
            assert!(
                wrong(&shadow, 0..64, 128..160) > 0,
                "far corner of the picture comes after the cursor"
            );
        }
    }
    assert!(checked_order);
    assert_eq!(wrong(&shadow, 0..w, 0..h), 0);
}

/// Картинка сверху (четверть кадра), ниже много текста, курсор на картинке. Картинки у
/// курсора не ждут весь текст, текст при этом грузится фоном, а дальние картинки последние.
#[test]
fn hot_zone_pictures_do_not_wait_for_all_text() {
    let (w, h) = (640usize, 640usize);
    let mut v = 9u32;
    let frame: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            v ^= v << 13;
            v ^= v >> 17;
            v ^= v << 5;
            if i / w < h / 4 {
                [v as u8, (v >> 8) as u8, (v >> 16) as u8, 255]
            } else if v % 5 == 0 {
                [(v >> 8) as u8, 180, 90, 255]
            } else {
                [30, 30, 30, 255]
            }
        })
        .collect();
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let epoch = MediaEpoch::default();
    let mut enc = TileEncoderSession::new(640, 640, epoch, &cfg).expect("enc");
    enc.set_motion_quality(5);
    enc.set_cursor(Some((600, 20)));
    enc.set_hot_radius(96);
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), epoch).expect("shadow");
    let mut out = lib_protocol::bytes::BytesMut::new();

    let wrong = |shadow: &TileShadowBuffer,
                 xs: std::ops::Range<usize>,
                 ys: std::ops::Range<usize>| {
        let stride = shadow.stride_bytes();
        ys.flat_map(|y| xs.clone().map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let p = (y * w + x) * 4;
                let want = crate::tile::ycocg::bgr_to_ycocg(frame[p], frame[p + 1], frame[p + 2]);
                let at = y * stride + x;
                (shadow.y_plane[at], shadow.co_plane[at], shadow.cg_plane[at]) != want
            })
            .count()
    };

    let (mut hot_done, mut far_done) = (false, false);
    for tick in 0..1500u64 {
        let opts = EncodeOptions {
            dt: Millis(17),
            hw_available: false,
            force_420: false,
            enable_rir: true,
            enable_copy_rect: true,
            force_keyframe: false,
            max_frame_wire_bytes: Some(12_000),
        };
        enc.encode_frame(FrameRef::dense(&frame, 640), &cfg, opts, &mut out, |_| {})
            .expect("encode");
        if out.is_empty() {
            continue;
        }
        dec.decode_frame_at(&out, &mut shadow, tick * 17)
            .expect("decode");
        if !hot_done && wrong(&shadow, 576..640, 0..48) == 0 {
            hot_done = true;
            let text_left = wrong(&shadow, 0..w, h / 4..h);
            assert!(text_left > 0, "hot picture must not wait for all text");
        }
        if !far_done && wrong(&shadow, 0..64, 0..48) == 0 {
            far_done = true;
            assert!(hot_done);
            assert_eq!(wrong(&shadow, 0..w, h / 4..h), 0, "far pictures come last");
        }
    }
    assert!(far_done);
    assert_eq!(wrong(&shadow, 0..w, 0..h), 0);
}
