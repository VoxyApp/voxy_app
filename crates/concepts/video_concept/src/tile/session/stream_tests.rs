//! Пороги этапа 1: ложноположительные < 1%, ложноотрицательные < 10% через 1 с.

use super::{EncodeOptions, TileEncoderSession};
use crate::control::{PowerProfile, VideoEncoderConfig};
use crate::types::{FrameRef, MediaEpoch, Millis, TileIndex};

const W: usize = 640;
const H: usize = 384;
/// "Окно видео" по границам тайлов.
const VIDEO: (usize, usize, usize, usize) = (320, 96, 512, 224);

fn rnd(v: &mut u32) -> u32 {
    *v ^= *v << 13;
    *v ^= *v >> 17;
    *v ^= *v << 5;
    *v
}

/// Страница высотой в два экрана: редкий "текст" и, если нужно, шумные "фото".
fn page(photos: bool) -> Vec<u8> {
    let mut v = 11u32;
    (0..W * H * 2)
        .flat_map(|i| {
            let (x, y) = (i % W, i / W);
            let r = rnd(&mut v);
            if photos && (y / 96) % 2 == 0 && (x / 160) % 2 == 0 {
                [r as u8, (r >> 8) as u8, (r >> 16) as u8, 255]
            } else if y % 20 < 12 && r % 9 == 0 {
                [200, 200, 200, 255]
            } else {
                [30, 30, 30, 255]
            }
        })
        .collect()
}

fn draw_video(frame: &mut [u8], n: usize) {
    let mut v = 1000 + n as u32;
    for y in VIDEO.1..VIDEO.3 {
        for x in VIDEO.0..VIDEO.2 {
            let r = rnd(&mut v);
            frame[(y * W + x) * 4..][..3].copy_from_slice(&[r as u8, (r >> 8) as u8, n as u8]);
        }
    }
}

struct Run {
    enc: TileEncoderSession,
    cfg: VideoEncoderConfig,
    out: lib_protocol::bytes::BytesMut,
    limit: Option<u32>,
}

impl Run {
    fn new(limit: Option<u32>) -> Self {
        let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
        let mut enc =
            TileEncoderSession::new(W as u16, H as u16, MediaEpoch::default(), &cfg).expect("enc");
        enc.set_stream_detection(true);
        Self {
            enc,
            cfg,
            out: lib_protocol::bytes::BytesMut::new(),
            limit,
        }
    }

    fn tick(&mut self, frame: &[u8]) {
        let opts = EncodeOptions {
            dt: Millis(17),
            hw_available: false,
            force_420: false,
            enable_rir: true,
            enable_copy_rect: true,
            force_keyframe: false,
            max_frame_wire_bytes: self.limit,
        };
        self.enc
            .encode_frame(
                FrameRef::dense(frame, W as u16),
                &self.cfg,
                opts,
                &mut self.out,
                |_| {},
            )
            .expect("encode");
    }

    /// (% не-видео тайлов, помеченных `Stream`; % видео-тайлов, не помеченных).
    fn errors(&self, video: bool) -> (usize, usize) {
        let grid = self.enc.grid();
        let (mut fp, mut other, mut missed, mut moving) = (0, 0, 0, 0);
        for i in 0..grid.total_tiles.as_u16() {
            let tiles_x = grid.tiles_x.as_usize();
            let (x, y) = (usize::from(i) % tiles_x * 32, usize::from(i) / tiles_x * 16);
            let inside = video && x >= VIDEO.0 && x < VIDEO.2 && y >= VIDEO.1 && y < VIDEO.3;
            let marked = self.enc.stream_tiles().is_set(TileIndex(i));
            if inside {
                moving += 1;
                missed += usize::from(!marked);
            } else {
                other += 1;
                fp += usize::from(marked);
            }
        }
        (fp * 100 / other, missed * 100 / moving.max(1))
    }
}

fn play_video(run: &mut Run, warmup: usize) {
    let mut frame = page(false)[..W * H * 4].to_vec();
    run.tick(&frame);
    for tick in 0..warmup + 120 {
        draw_video(&mut frame, tick / 2);
        run.tick(&frame);
        if tick >= warmup {
            let (fp, missed) = run.errors(true);
            assert!(fp < 1, "tick {tick}: false positives {fp}%");
            assert!(missed < 10, "tick {tick}: missed {missed}%");
        }
    }
    // Пауза: через полсекунды всё снова статика.
    for _ in 0..60 {
        run.tick(&frame);
    }
    assert!(run.enc.stream_tiles().is_empty());
}

#[test]
fn video_in_a_window_is_detected_and_released() {
    play_video(&mut Run::new(None), 60);
}

#[test]
fn video_is_detected_when_frames_are_skipped() {
    play_video(&mut Run::new(Some(12_750)), 150);
}

#[test]
fn fast_scroll_is_not_stream() {
    for photos in [false, true] {
        let page = page(photos);
        let mut run = Run::new(None);
        let mut offset = 0;
        for tick in 0..180 {
            offset = (offset + if tick < 90 { 11 } else { 3 }) % H;
            run.tick(&page[offset * W * 4..(offset + H) * W * 4]);
            let (fp, _) = run.errors(false);
            assert!(fp < 1, "photos {photos}, tick {tick}: {fp}%");
        }
    }
}

#[test]
fn typing_and_blinking_cursor_are_not_stream() {
    let mut frame = page(false)[..W * H * 4].to_vec();
    let mut run = Run::new(None);
    for tick in 0..240 {
        let x = 40 + (tick / 6) % 60 * 8;
        let color = if tick % 6 < 3 { 220 } else { 30 };
        for y in 200..214 {
            frame[(y * W + x) * 4..(y * W + x + 2) * 4].fill(color);
        }
        run.tick(&frame);
        assert!(run.enc.stream_tiles().is_empty(), "tick {tick}");
    }
}

#[test]
fn detector_is_off_by_default() {
    let cfg = VideoEncoderConfig::default_1080p60(PowerProfile::Desktop);
    let enc = TileEncoderSession::new(W as u16, H as u16, MediaEpoch::default(), &cfg);
    assert!(enc.expect("enc").stream_tiles().is_empty());
}
