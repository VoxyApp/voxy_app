use lib_protocol::bytes::BytesMut;
use video_concept::control::{PowerProfile, VideoEncoderConfig};
use video_concept::shadow::TileShadowBuffer;
use video_concept::tile::session::{EncodeOptions, TileDecoderSession, TileEncoderSession};
use video_concept::types::{FrameRef, MediaEpoch, Millis};

fn make_gray_noise(w: usize, h: usize, seed: u32) -> Vec<u8> {
    let mut v = seed | 1;
    (0..w * h)
        .flat_map(|_| {
            v ^= v << 13;
            v ^= v >> 17;
            v ^= v << 5;
            let g = v as u8;
            [g, g, g, 255]
        })
        .collect()
}

/// Скроллит только внутреннюю область [top..h-bottom, left..w], оставляя панели неподвижными.
fn scroll_with_fixed_panels(
    frame: &mut [u8],
    w: usize,
    h: usize,
    top: usize,
    bottom: usize,
    left: usize,
    dy_up: usize,
) {
    let body_h = h - top - bottom;
    let mut saved = vec![0u8; dy_up * (w - left) * 4];
    for r in 0..dy_up {
        let src = ((top + r) * w + left) * 4;
        let dst = r * (w - left) * 4;
        saved[dst..dst + (w - left) * 4].copy_from_slice(&frame[src..src + (w - left) * 4]);
    }
    for r in 0..body_h - dy_up {
        let src = ((top + r + dy_up) * w + left) * 4;
        let dst = ((top + r) * w + left) * 4;
        frame.copy_within(src..src + (w - left) * 4, dst);
    }
    for r in 0..dy_up {
        let src = r * (w - left) * 4;
        let dst = ((top + body_h - dy_up + r) * w + left) * 4;
        frame[dst..dst + (w - left) * 4].copy_from_slice(&saved[src..src + (w - left) * 4]);
    }
}

fn count_wrong_y(
    shadow: &TileShadowBuffer,
    frame: &[u8],
    w: usize,
    y_range: std::ops::Range<usize>,
) -> usize {
    let stride = shadow.stride_bytes();
    let mut wrong = 0;
    for y in y_range {
        for x in 0..w {
            if shadow.y_plane[y * stride + x] != frame[(y * w + x) * 4] {
                wrong += 1;
            }
        }
    }
    wrong
}

#[test]
fn shadow_matches_source_across_resolutions_and_fixed_panels() {
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let mut buf = BytesMut::new();

    for (w, h) in [(366usize, 250usize), (640, 480), (800, 450)] {
        let mut enc =
            TileEncoderSession::new(w as u16, h as u16, MediaEpoch::default(), &cfg).unwrap();
        let mut dec = TileDecoderSession::new();
        let mut shadow = TileShadowBuffer::new(enc.grid(), MediaEpoch::default()).unwrap();
        let mut frame = make_gray_noise(w, h, (w * 31 + h) as u32);

        let opts = EncodeOptions {
            dt: Millis(16),
            hw_available: false,
            force_420: false,
            enable_rir: false,
            enable_copy_rect: true,
            force_keyframe: false,
            max_frame_wire_bytes: None,
        };

        for tick in 0..30u64 {
            enc.encode_frame(
                FrameRef::dense(&frame, w as u16),
                &cfg,
                opts,
                &mut buf,
                |_| {},
            )
            .unwrap();
            if !buf.is_empty() {
                dec.decode_frame_at(&buf, &mut shadow, tick * 16).unwrap();
            }

            assert_eq!(
                count_wrong_y(&shadow, &frame, w, 0..h),
                0,
                "mismatch at {w}x{h} tick {tick}"
            );
            // Неподвижная шапка 32 px, футер 24 px и левая панель 64 px.
            scroll_with_fixed_panels(&mut frame, w, h, 32, 24, 64, 7);
        }
    }
}

#[test]
fn coarse_scroll_refines_to_exact_after_stop() {
    let (w, h) = (480usize, 320usize);
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let mut enc = TileEncoderSession::new(w as u16, h as u16, MediaEpoch::default(), &cfg).unwrap();
    enc.set_motion_quality(5);
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), MediaEpoch::default()).unwrap();
    let mut frame = make_gray_noise(w, h, 77);
    let mut buf = BytesMut::new();

    let opts = EncodeOptions {
        dt: Millis(16),
        hw_available: false,
        force_420: false,
        enable_rir: true,
        enable_copy_rect: true,
        force_keyframe: false,
        max_frame_wire_bytes: Some(16 * 1024),
    };

    for tick in 0..140u64 {
        if tick < 25 {
            frame.rotate_left(11 * w * 4);
        }
        enc.encode_frame(
            FrameRef::dense(&frame, w as u16),
            &cfg,
            opts,
            &mut buf,
            |_| {},
        )
        .unwrap();
        if !buf.is_empty() {
            dec.decode_frame_at(&buf, &mut shadow, tick * 16).unwrap();
        }
    }
    assert_eq!(count_wrong_y(&shadow, &frame, w, 0..h), 0);
}

#[test]
fn slow_continuous_scroll_refines_in_motion() {
    let (w, h) = (480usize, 320usize);
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let mut enc = TileEncoderSession::new(w as u16, h as u16, MediaEpoch::default(), &cfg).unwrap();
    enc.set_motion_quality(5);
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), MediaEpoch::default()).unwrap();
    let mut frame = make_gray_noise(w, h, 99);
    let mut buf = BytesMut::new();

    let opts = EncodeOptions {
        dt: Millis(16),
        hw_available: false,
        force_420: false,
        enable_rir: true,
        enable_copy_rect: true,
        force_keyframe: false,
        max_frame_wire_bytes: Some(24 * 1024),
    };

    // Непрерывный медленный скролл (5 px/tick): строки, вошедшие > 200 мс назад,
    // должны доехать до верхней половины экрана уже уточнёнными без остановки.
    for tick in 0..80u64 {
        if tick > 0 {
            frame.rotate_left(5 * w * 4);
        }
        enc.encode_frame(
            FrameRef::dense(&frame, w as u16),
            &cfg,
            opts,
            &mut buf,
            |_| {},
        )
        .unwrap();
        if !buf.is_empty() {
            dec.decode_frame_at(&buf, &mut shadow, tick * 16).unwrap();
        }
    }
    assert_eq!(
        count_wrong_y(&shadow, &frame, w, 0..h / 2),
        0,
        "top half should be refined during continuous slow scroll"
    );
}
