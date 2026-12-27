use super::*;
use crate::control::{PowerProfile, VideoEncoderConfig};
use crate::format::VideoCodecId;
use crate::shadow::{TILE_STALE_TIMEOUT_MS, TileShadowBuffer};
use crate::tile::TileGrid;
use crate::types::{FrameId, FrameRef, MediaEpoch, Millis, Pixels, Stride, TileIndex};

struct SimChannel {
    rng: u64,
    loss_pct: u8,
    dup_pct: u8,
    reorder: bool,
    queue: Vec<Vec<u8>>,
}

impl SimChannel {
    fn new(seed: u64, loss_pct: u8, dup_pct: u8, reorder: bool) -> Self {
        Self {
            rng: seed | 1,
            loss_pct,
            dup_pct,
            reorder,
            queue: Vec::new(),
        }
    }

    fn next_u64(&mut self) -> u64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        self.rng
    }

    fn send(&mut self, datagram: &[u8]) {
        if (self.next_u64() % 100) < u64::from(self.loss_pct) {
            return;
        }
        self.queue.push(datagram.to_vec());
        if (self.next_u64() % 100) < u64::from(self.dup_pct) {
            self.queue.push(datagram.to_vec());
        }
    }

    fn drain(&mut self) -> Vec<Vec<u8>> {
        let mut out = std::mem::take(&mut self.queue);
        if self.reorder && out.len() > 1 {
            for i in (1..out.len()).rev() {
                let j = (self.next_u64() as usize) % (i + 1);
                out.swap(i, j);
            }
        }
        out
    }
}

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
    enc.encode_frame(
        FrameRef::dense(&frame_a, w),
        &cfg,
        opts,
        |d| {
            dec.decode_datagram_at(d, &mut shadow, 0).unwrap();
        },
        |_| {},
    )
    .unwrap();

    // 2. Резкая смена всего экрана на B -> уходит в half-res полосы
    let rep = enc
        .encode_frame(
            FrameRef::dense(&frame_b, w),
            &cfg,
            opts,
            |d| {
                dec.decode_datagram_at(d, &mut shadow, 16).unwrap();
            },
            |_| {},
        )
        .unwrap();
    assert!(!rep.skipped);
    assert!(shadow.is_full_for_switch());

    // 3. Дальше экран B статичен -> повторы досылают точную картинку
    for tick in 2..120u64 {
        enc.encode_frame(
            FrameRef::dense(&frame_b, w),
            &cfg,
            opts,
            |d| {
                dec.decode_datagram_at(d, &mut shadow, tick * 16).unwrap();
            },
            |_| {},
        )
        .unwrap();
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
fn roundtrip_scroll_over_reordered_channel() {
    let (w, h) = (640u16, 480u16);
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let epoch = MediaEpoch::new_masked(1);
    let mut enc = TileEncoderSession::new(w, h, epoch, &cfg).unwrap();
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), epoch).unwrap();
    let mut ch = SimChannel::new(42, 0, 15, true);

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
    enc.encode_frame(FrameRef::dense(&f0, w), &cfg, opts, |d| ch.send(d), |_| {})
        .unwrap();
    for pkt in ch.drain() {
        dec.decode_datagram_at(&pkt, &mut shadow, 0).unwrap();
    }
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
            |d| ch.send(d),
            |_| {},
        )
        .unwrap();
    assert!(rep.copy_moves > 0);

    for pkt in ch.drain() {
        dec.decode_datagram_at(&pkt, &mut shadow, 16).unwrap();
    }
}

#[test]
fn codec_switch_returns_with_full_frame() {
    let (w, h) = (320u16, 240u16);
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::MobileEco);
    let epoch = MediaEpoch::new_masked(1);
    let mut enc = TileEncoderSession::new(w, h, epoch, &cfg).unwrap();
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), epoch).unwrap();

    let frame_a = make_solid_frame(w as usize, h as usize, [40, 80, 120]);
    let frame_noise = make_frame(w as usize, h as usize, 7);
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
    enc.encode_frame(
        FrameRef::dense(&frame_a, w),
        &cfg,
        base_opts,
        |d| {
            dec.decode_datagram_at(d, &mut shadow, 0).unwrap();
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(enc.active_codec(), VideoCodecId::VoxyTile);

    // 2. Шумный кадр -> уход в H264Hw
    enc.encode_frame(
        FrameRef::dense(&frame_noise, w),
        &cfg,
        base_opts,
        |_| {},
        |_| {},
    )
    .unwrap();
    assert_eq!(enc.active_codec(), VideoCodecId::H264Hw);

    // 3. Экран меняется на B и замирает -> возврат в VoxyTile
    let mut returned = false;
    for step in 0..30 {
        let rep = enc
            .encode_frame(
                FrameRef::dense(&frame_b, w),
                &cfg,
                base_opts,
                |d| {
                    dec.decode_datagram_at(d, &mut shadow, 1000 + step * 250)
                        .unwrap();
                },
                |_| {},
            )
            .unwrap();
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
        |_| {},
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
                |_| {},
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
        let rep = enc
            .encode_frame(
                FrameRef::dense(&frame, 640),
                &cfg,
                opts,
                |d| {
                    dec.decode_datagram_at(d, &mut shadow, tick as u64 * 16)
                        .expect("decode");
                },
                |_| {},
            )
            .expect("encode");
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
    let mut lossy = SimChannel::new(7, 25, 0, true);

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

    enc.encode_frame(
        FrameRef::dense(&frame, w),
        &cfg,
        opts,
        |d| lossy.send(d),
        |_| {},
    )
    .unwrap();
    for pkt in lossy.drain() {
        dec.decode_datagram_at(&pkt, &mut shadow, 0).unwrap();
    }
    assert!(!shadow.is_full_for_switch());

    // Собираем недостающие тайлы и запрашиваем точечный ретрансмит (NACK).
    let mut missing = vec![TileIndex(0); enc.grid().total_tiles.as_usize()];
    let n = shadow.collect_missing_tiles(&mut missing);
    assert!(n > 0);
    enc.request_retransmit(&missing[..n]);

    // Следующий кадр статичный и без RIR — уедут только запрошенные тайлы.
    enc.encode_frame(
        FrameRef::dense(&frame, w),
        &cfg,
        EncodeOptions {
            force_keyframe: false,
            ..opts
        },
        |d| {
            dec.decode_datagram_at(d, &mut shadow, 16).unwrap();
        },
        |_| {},
    )
    .unwrap();
    assert!(shadow.is_full_for_switch());
}

fn frame_datagrams(
    enc: &mut TileEncoderSession,
    cfg: &VideoEncoderConfig,
    scroll: usize,
    force_keyframe: bool,
) -> Vec<Vec<u8>> {
    let opts = EncodeOptions {
        dt: Millis(16),
        hw_available: false,
        force_420: false,
        enable_rir: true,
        enable_copy_rect: true,
        force_keyframe,
        max_frame_wire_bytes: None,
    };
    let mut out = Vec::new();
    let frame = make_frame(640, 480, scroll);
    enc.encode_frame(
        FrameRef::dense(&frame, 640),
        cfg,
        opts,
        |d| out.push(d.to_vec()),
        |_| {},
    )
    .expect("encode");
    out
}

#[test]
fn lost_scroll_frame_does_not_stall_decoder() {
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let mut enc = TileEncoderSession::new(640, 480, MediaEpoch::default(), &cfg).expect("enc");
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), MediaEpoch::default()).expect("shadow");
    for scroll in [0, 11] {
        for d in frame_datagrams(&mut enc, &cfg, scroll, false) {
            dec.decode_datagram(&d, &mut shadow).expect("decode");
        }
    }
    let _lost = frame_datagrams(&mut enc, &cfg, 22, false);
    for d in frame_datagrams(&mut enc, &cfg, 33, false) {
        dec.decode_datagram(&d, &mut shadow)
            .expect("decode after gap");
    }
    let refresh = dec.take_refresh().expect("refresh requested");
    assert!(dec.take_refresh().is_none());
    enc.request_retransmit_mask(&refresh);
    assert!(enc.pending_count() > 0);
}

#[test]
fn late_datagram_of_old_epoch_is_dropped() {
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let mut enc = TileEncoderSession::new(640, 480, MediaEpoch::default(), &cfg).expect("enc");
    let mut dec = TileDecoderSession::new();
    let mut shadow = TileShadowBuffer::new(enc.grid(), MediaEpoch::default()).expect("shadow");
    let old = frame_datagrams(&mut enc, &cfg, 0, false);
    for d in &old {
        dec.decode_datagram(d, &mut shadow).expect("decode");
    }
    for d in frame_datagrams(&mut enc, &cfg, 0, true) {
        dec.decode_datagram(&d, &mut shadow).expect("decode");
    }
    let epoch = shadow.active_epoch();
    assert_eq!(dec.decode_datagram(&old[0], &mut shadow), Ok(0));
    assert_eq!(shadow.active_epoch(), epoch);
    assert!(shadow.is_full_for_switch());
}

#[test]
fn changed_tiles_are_repeated_then_go_silent() {
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let mut enc = TileEncoderSession::new(640, 480, MediaEpoch::default(), &cfg).expect("enc");
    let _key = frame_datagrams(&mut enc, &cfg, 0, false);
    // 2 с статики: повторы ключевого кадра уходят, дальше тишина.
    let sent: Vec<usize> = (0..125)
        .map(|_| frame_datagrams(&mut enc, &cfg, 0, false).len())
        .collect();
    assert!(sent.iter().any(|&n| n > 0));
    assert!(sent[60..].iter().all(|&n| n == 0));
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
        enc.encode_frame(
            FrameRef::dense(&frame, w as u16),
            &cfg,
            opts,
            |d| {
                dec.decode_datagram_at(d, &mut shadow, tick * 16)
                    .expect("decode");
            },
            |_| {},
        )
        .expect("encode");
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
        enc.encode_frame(
            FrameRef::dense(&frame, w as u16),
            &cfg,
            opts,
            |d| {
                dec.decode_datagram_at(d, &mut shadow, tick * 16)
                    .expect("decode");
            },
            |_| {},
        )
        .expect("encode");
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
        enc.encode_frame(
            FrameRef::dense(&frame, w as u16),
            &cfg,
            limited(6 * 1024),
            |d| {
                dec.decode_datagram_at(d, &mut shadow, tick as u64 * 16)
                    .expect("decode");
            },
            |_| {},
        )
        .expect("encode");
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
        let rep = enc
            .encode_frame(
                FrameRef::dense(&frame, w as u16),
                &cfg,
                limited(2 * 1024),
                |d| {
                    dec.decode_datagram_at(d, &mut shadow, tick * 16)
                        .expect("decode");
                },
                |_| {},
            )
            .expect("encode");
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
    enc.encode_frame(
        FrameRef::dense(&frame, w as u16),
        &cfg,
        limited(2 * 1024),
        |d| {
            dec.decode_datagram_at(d, &mut shadow, 0).expect("decode");
        },
        |_| {},
    )
    .expect("encode");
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
        enc.encode_frame(
            frame,
            &cfg,
            opts,
            |d| {
                dec.decode_datagram_at(d, &mut shadow, 0).unwrap();
            },
            |_| {},
        )
        .unwrap();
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
