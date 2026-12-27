use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use lib_protocol::bytes::BytesMut;
use std::sync::Mutex;
use video_concept::consts::DATAGRAM_HEADER_BYTES;
use video_concept::control::{
    AdaptiveController, FrameEncodeStats, PowerProfile, VideoEncoderConfig,
};
use video_concept::format::VideoCodecId;
use video_concept::shadow::TileShadowBuffer;
use video_concept::tile::batch::{TileBatchIter, TileBatchWriter};
use video_concept::tile::codec::{VoxyTileDecoder, VoxyTileEncoder};
use video_concept::tile::diff::diff_bgra_frames;
use video_concept::tile::session::{EncodeOptions, TileDecoderSession, TileEncoderSession};
use video_concept::tile::{TileDirtyMask, TileGrid, TileScratch};
use video_concept::types::{FrameId, FrameRef, MediaEpoch, Millis, Stride};

static ALLOC_TEST_LOCK: Mutex<()> = Mutex::new(());

struct CountingAlloc;

static TRACKING: AtomicBool = AtomicBool::new(false);
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if TRACKING.load(Ordering::Relaxed) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

fn fill_pattern(buf: &mut [u8], w: usize, h: usize, seed: u32, scroll_px: usize) {
    for y in 0..h {
        let sy = (y + scroll_px) % h;
        let row_seed = (sy as u32).wrapping_mul(2654435761) ^ seed;
        for x in 0..w {
            let off = (y * w + x) * 4;
            let v = ((row_seed ^ (x as u32).wrapping_mul(37)) >> 24) as u8;
            buf[off] = v;
            buf[off + 1] = v.wrapping_add(40);
            buf[off + 2] = v.wrapping_add(80);
            buf[off + 3] = 255;
        }
    }
}

#[test]
fn voxy_tile_full_pipeline_zero_alloc() {
    let _guard = ALLOC_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::MobileBalanced);
    let grid = TileGrid::from_dimensions(cfg.width, cfg.height).unwrap();
    let stride = Stride(grid.padded_width.as_u16() * 4);
    let buf_size = grid.padded_height.as_usize() * stride.as_usize();

    let prev = vec![32u8; buf_size];
    let mut curr = vec![32u8; buf_size];
    for i in 0..30 {
        curr[i * 128 + 4] = 200;
    }

    // Один тайл заполняем шумом, чтобы в zero-alloc проверке проходила и ветка Packed420.
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    for row in 0..16usize {
        let off = row * stride.as_usize();
        for chunk in curr[off..off + 128].chunks_exact_mut(4) {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            chunk[0] = state as u8;
            chunk[1] = (state >> 8) as u8;
            chunk[2] = (state >> 16) as u8;
            chunk[3] = 255;
        }
    }

    let mut mask = TileDirtyMask::new();
    let mut enc_scratch = TileScratch::new_boxed();
    let mut dec_scratch = TileScratch::new_boxed();
    let mut datagram_buf = vec![0u8; cfg.max_datagram_payload()];
    let epoch = MediaEpoch::new_masked(1);
    let mut shadow = TileShadowBuffer::new(grid, epoch).unwrap();
    let mut adaptive = AdaptiveController::new(VideoCodecId::VoxyTile, epoch);
    let max_tile_payload = cfg.max_tile_payload();
    let prefer_packed = cfg.power_profile.prefer_packed_over_raw();

    ALLOC_COUNT.store(0, Ordering::SeqCst);
    TRACKING.store(true, Ordering::SeqCst);

    for frame_idx in 0u16..100 {
        diff_bgra_frames(&prev, &curr, stride, grid, &mut mask);
        let planned_dirty = mask.dirty_count();
        let mut stats = FrameEncodeStats::new();
        let mut batch = TileBatchWriter::new(&mut datagram_buf);

        for idx in mask.iter_dirty() {
            let coord = grid.index_to_coord(idx).unwrap();
            let enc = VoxyTileEncoder::encode_tile(
                &curr,
                stride,
                grid,
                coord,
                FrameId::new_masked(frame_idx),
                epoch,
                max_tile_payload,
                false,
                prefer_packed,
                &mut enc_scratch,
            )
            .unwrap();

            stats.record_tile(enc.subheader.mode);

            let payload = &enc_scratch.compressed[..enc.payload_len];
            if !batch.try_push(enc.subheader, payload) {
                stats.datagram_count = stats.datagram_count.saturating_add(1);
                stats.wire_bytes = stats
                    .wire_bytes
                    .saturating_add((DATAGRAM_HEADER_BYTES + batch.len()) as u32);

                for item in TileBatchIter::new(batch.as_slice()) {
                    let (sub, data) = item.unwrap();
                    VoxyTileDecoder::decode_tile(
                        sub,
                        data,
                        &mut shadow,
                        &mut dec_scratch,
                        u64::from(frame_idx) * 16,
                    )
                    .unwrap();
                }
                batch.clear();
                assert!(batch.try_push(enc.subheader, payload));
            }

            assert!(
                adaptive
                    .check_early_abort(planned_dirty, stats, cfg.power_profile, true)
                    .is_none()
            );
        }

        if !batch.is_empty() {
            stats.datagram_count = stats.datagram_count.saturating_add(1);
            stats.wire_bytes = stats
                .wire_bytes
                .saturating_add((DATAGRAM_HEADER_BYTES + batch.len()) as u32);

            for item in TileBatchIter::new(batch.as_slice()) {
                let (sub, data) = item.unwrap();
                VoxyTileDecoder::decode_tile(
                    sub,
                    data,
                    &mut shadow,
                    &mut dec_scratch,
                    u64::from(frame_idx) * 16,
                )
                .unwrap();
            }
        }

        let switched =
            adaptive.evaluate(grid.total_tiles, stats, Millis(16), cfg.power_profile, true);
        assert!(switched.is_none());

        let rects = shadow.dirty_rects();
        std::hint::black_box(rects.len());
        shadow.clear_dirty();
    }

    TRACKING.store(false, Ordering::SeqCst);
    let allocs = ALLOC_COUNT.load(Ordering::SeqCst);
    assert_eq!(
        allocs, 0,
        "expected 0 allocations in hot path, got {allocs}"
    );
}

#[test]
fn session_scroll_and_screen_switch_zero_alloc() {
    let _guard = ALLOC_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    let (w, h) = (1280u16, 720u16);
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let epoch = MediaEpoch::new_masked(1);
    let mut enc = TileEncoderSession::new(w, h, epoch, &cfg).unwrap();
    enc.set_motion_quality(5);
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), epoch).unwrap();

    let mut frame_a = vec![0u8; w as usize * h as usize * 4];
    let mut frame_b = vec![0u8; w as usize * h as usize * 4];
    fill_pattern(&mut frame_a, w as usize, h as usize, 0x1234_5678, 0);
    fill_pattern(&mut frame_b, w as usize, h as usize, 0x9ABC_DEF0, 0);

    let opts = EncodeOptions {
        dt: Millis(16),
        hw_available: false,
        force_420: false,
        enable_rir: true,
        enable_copy_rect: true,
        force_keyframe: false,
        max_frame_wire_bytes: Some(32 * 1024),
    };

    let mut frame_buf = BytesMut::with_capacity(512 * 1024);
    let mut now_ms = 0u64;
    let mut run_frame = |enc: &mut TileEncoderSession,
                         dec: &mut TileDecoderSession,
                         shadow: &mut TileShadowBuffer,
                         buf: &mut BytesMut,
                         frame: &[u8],
                         now: &mut u64| {
        enc.encode_frame(FrameRef::dense(frame, w), &cfg, opts, buf, |_| {})
            .unwrap();
        if !buf.is_empty() {
            dec.decode_frame_at(buf, shadow, *now).unwrap();
        }
        let rects = shadow.dirty_rects();
        std::hint::black_box(rects.len());
        shadow.clear_dirty();
        *now += 16;
    };

    // Прогрев: кейфрейм, несколько тиков скролла и полная смена экрана (прогревает strip_workers).
    run_frame(
        &mut enc,
        &mut dec,
        &mut shadow,
        &mut frame_buf,
        &frame_a,
        &mut now_ms,
    );
    for _ in 0..4 {
        frame_a.rotate_left(11 * w as usize * 4);
        run_frame(
            &mut enc,
            &mut dec,
            &mut shadow,
            &mut frame_buf,
            &frame_a,
            &mut now_ms,
        );
    }
    run_frame(
        &mut enc,
        &mut dec,
        &mut shadow,
        &mut frame_buf,
        &frame_b,
        &mut now_ms,
    );
    for _ in 0..20 {
        run_frame(
            &mut enc,
            &mut dec,
            &mut shadow,
            &mut frame_buf,
            &frame_b,
            &mut now_ms,
        );
    }

    // Горячий путь: скролл + полная смена экрана + доводка без аллокаций.
    ALLOC_COUNT.store(0, Ordering::SeqCst);
    TRACKING.store(true, Ordering::SeqCst);

    for _ in 0..15 {
        frame_b.rotate_left(11 * w as usize * 4);
        run_frame(
            &mut enc,
            &mut dec,
            &mut shadow,
            &mut frame_buf,
            &frame_b,
            &mut now_ms,
        );
    }
    run_frame(
        &mut enc,
        &mut dec,
        &mut shadow,
        &mut frame_buf,
        &frame_a,
        &mut now_ms,
    );
    for _ in 0..20 {
        run_frame(
            &mut enc,
            &mut dec,
            &mut shadow,
            &mut frame_buf,
            &frame_a,
            &mut now_ms,
        );
    }

    TRACKING.store(false, Ordering::SeqCst);
    let allocs = ALLOC_COUNT.load(Ordering::SeqCst);
    assert_eq!(
        allocs, 0,
        "expected 0 allocations in session hot path, got {allocs}"
    );
}
