use std::env;
use std::path::Path;
use std::time::{Duration, Instant};

use image::{ImageBuffer, Rgba};

use lib_protocol::bytes::BytesMut;
use video_concept::control::{PowerProfile, VideoEncoderConfig};
use video_concept::shadow::TileShadowBuffer;
use video_concept::tile::session::{EncodeOptions, TileDecoderSession, TileEncoderSession};
use video_concept::types::{FrameRef, MediaEpoch, Millis};

struct RunOptions {
    profile: PowerProfile,
    independent_keyframes: bool,
    enable_rir: bool,
    hw_available: bool,
    save_outputs: bool,
    fps: u32,
}

#[derive(Default)]
struct SequenceTotals {
    frames: usize,
    voxy_frames: usize,
    aborted_frames: usize,
    hw_bypassed_frames: usize,
    total_dirty_tiles: u64,
    total_payload_bytes: u64,
    total_wire_bytes: u64,
    total_datagrams: u64,
    total_diff_time: Duration,
    total_enc_time: Duration,
    total_dec_time: Duration,
    min_psnr: f64,
    sum_psnr: f64,
    finite_psnr_frames: usize,
}

impl SequenceTotals {
    fn new() -> Self {
        Self {
            min_psnr: f64::INFINITY,
            ..Self::default()
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn record_voxy(
        &mut self,
        dirty_tiles: usize,
        payload_bytes: usize,
        wire_bytes: u32,
        datagrams: u16,
        diff_time: Duration,
        enc_time: Duration,
        dec_time: Duration,
        psnr: f64,
    ) {
        self.frames += 1;
        self.voxy_frames += 1;
        self.total_dirty_tiles += dirty_tiles as u64;
        self.total_payload_bytes += payload_bytes as u64;
        self.total_wire_bytes += wire_bytes as u64;
        self.total_datagrams += datagrams as u64;
        self.total_diff_time += diff_time;
        self.total_enc_time += enc_time;
        self.total_dec_time += dec_time;
        if psnr < self.min_psnr {
            self.min_psnr = psnr;
        }
        if psnr.is_finite() {
            self.sum_psnr += psnr;
            self.finite_psnr_frames += 1;
        }
    }

    fn record_aborted(&mut self, diff_time: Duration, enc_time: Duration) {
        self.frames += 1;
        self.aborted_frames += 1;
        self.total_diff_time += diff_time;
        self.total_enc_time += enc_time;
    }

    fn record_hw_bypass(&mut self, diff_time: Duration) {
        self.frames += 1;
        self.hw_bypassed_frames += 1;
        self.total_diff_time += diff_time;
    }

    fn print_summary(&self, fps: u32) {
        if self.frames <= 1 {
            return;
        }
        let n = self.frames as f64;
        let avg_wire_kb = (self.total_wire_bytes as f64 / n) / 1024.0;
        let est_mbps = (self.total_wire_bytes as f64 / n) * 8.0 * fps as f64 / 1_000_000.0;

        let psnr_str = if self.finite_psnr_frames > 0 {
            format!(
                "min={:.2} dB, avg={:.2} dB",
                self.min_psnr,
                self.sum_psnr / self.finite_psnr_frames as f64
            )
        } else {
            "N/A (all frames delegated to H264Hw)".to_string()
        };

        println!(
            "=== Sequence summary ({} frames @ {} FPS: voxy={}, abort_to_hw={}, hw_bypass={}) ===",
            self.frames, fps, self.voxy_frames, self.aborted_frames, self.hw_bypassed_frames,
        );
        println!(
            "  voxy wire: {:.1} KB ({} datagrams) | avg: {:.1} KB/frame (~{:.2} Mbps) | avg voxy dirty tiles: {:.1}",
            self.total_wire_bytes as f64 / 1024.0,
            self.total_datagrams,
            avg_wire_kb,
            est_mbps,
            self.total_dirty_tiles as f64 / n,
        );
        println!(
            "  avg times: diff={:.2} ms, encode={:.2} ms, decode={:.2} ms | PSNR: {psnr_str}",
            self.total_diff_time.as_secs_f64() * 1000.0 / n,
            self.total_enc_time.as_secs_f64() * 1000.0 / n,
            self.total_dec_time.as_secs_f64() * 1000.0 / n,
        );
    }
}

struct StreamSession {
    enc: TileEncoderSession,
    dec: TileDecoderSession,
    shadow: TileShadowBuffer,
    out_bgra: Vec<u8>,
    frame_buf: BytesMut,
}

impl StreamSession {
    fn new(w: u16, h: u16, epoch: MediaEpoch, cfg: &VideoEncoderConfig) -> Self {
        let enc = TileEncoderSession::new(w, h, epoch, cfg).expect("valid dimensions");
        let buf_len = enc.grid().padded_height.as_usize() * enc.dst_stride().as_usize();
        let shadow = TileShadowBuffer::new(enc.grid(), epoch).expect("valid shadow buffer");

        Self {
            enc,
            dec: TileDecoderSession::new(),
            shadow,
            out_bgra: vec![0u8; buf_len],
            frame_buf: BytesMut::with_capacity(256 * 1024),
        }
    }

    fn matches_resolution(&self, w: u16, h: u16) -> bool {
        self.enc.matches_resolution(w, h)
    }

    fn process_frame(
        &mut self,
        frame_idx: usize,
        name: &str,
        bgra: &[u8],
        cfg: &VideoEncoderConfig,
        opts: &RunOptions,
        totals: &mut SequenceTotals,
    ) {
        let w = self.enc.width();
        let h = self.enc.height();
        let total_tiles = self.enc.grid().total_tiles.as_usize();
        let dt = Millis(1000u32.div_ceil(opts.fps.max(1)));

        if opts.independent_keyframes {
            self.dec.reset_epoch(&mut self.shadow, self.enc.epoch());
        }

        let mut sizes = Vec::new();
        let mut dec_time = Duration::ZERO;
        let enc_opts = EncodeOptions {
            dt,
            hw_available: opts.hw_available,
            force_420: false,
            enable_rir: opts.enable_rir,
            enable_copy_rect: true,
            force_keyframe: opts.independent_keyframes,
            max_frame_wire_bytes: None,
        };

        let rep = self
            .enc
            .encode_frame(
                FrameRef::dense(bgra, w),
                cfg,
                enc_opts,
                &mut self.frame_buf,
                |sz| sizes.push(sz),
            )
            .expect("encode frame");

        if !self.frame_buf.is_empty() {
            let t_dec = Instant::now();
            self.dec
                .decode_frame(&self.frame_buf, &mut self.shadow)
                .expect("valid frame");
            dec_time += t_dec.elapsed();
        }

        if rep.hw_bypassed {
            let codec_note = match rep.switched_to {
                Some(next) => format!("SWITCH -> {next:?}"),
                None => "H264Hw (VoxyTile bypassed)".to_string(),
            };
            println!(
                "=== [#{frame_idx:02} DELTA] {name} ({w}x{h}, profile={:?}, codec={codec_note}) ===",
                cfg.power_profile,
            );
            println!(
                "  diff_dirty: {:4}/{:4} ({:5.1}%) | diff: {:.2} ms | voxy_wire: 0.0 KB (delegated to H264Hw)",
                rep.diff_dirty,
                total_tiles,
                rep.diff_dirty as f64 * 100.0 / total_tiles as f64,
                rep.diff_time.as_secs_f64() * 1000.0,
            );
            totals.record_hw_bypass(rep.diff_time);
            return;
        }

        let kind = if rep.is_keyframe { "KEY" } else { "DELTA" };

        if let Some(reason) = rep.early_abort {
            self.shadow.clear_dirty();
            let processed = rep.stats.dirty_tiles.as_usize();
            println!(
                "=== [#{frame_idx:02} {kind}] {name} ({w}x{h}, profile={:?}, codec=ABORT -> H264Hw [{reason:?}]) ===",
                cfg.power_profile,
            );
            println!(
                "  early abort at {processed} tiles | enc_before_abort: {:.2} ms",
                rep.enc_time.as_secs_f64() * 1000.0,
            );
            totals.record_aborted(rep.diff_time, rep.enc_time);
            return;
        }

        let dirty_rects = self.shadow.dirty_rects();
        self.shadow.clear_dirty();

        self.shadow
            .to_bgra8(&mut self.out_bgra, self.enc.dst_stride().as_usize());

        let mut sum_sq: u64 = 0;
        let mut max_err: u8 = 0;
        let dst_stride = self.enc.dst_stride().as_usize();
        for y in 0..h as usize {
            let src_row = y * w as usize * 4;
            let dec_row = y * dst_stride;
            for x in 0..w as usize {
                let src_off = src_row + x * 4;
                let dec_off = dec_row + x * 4;

                let db = bgra[src_off].abs_diff(self.out_bgra[dec_off]);
                let dg = bgra[src_off + 1].abs_diff(self.out_bgra[dec_off + 1]);
                let dr = bgra[src_off + 2].abs_diff(self.out_bgra[dec_off + 2]);

                sum_sq += (db as u64).pow(2) + (dg as u64).pow(2) + (dr as u64).pow(2);
                max_err = max_err.max(db).max(dg).max(dr);
            }
        }

        let mse = sum_sq as f64 / (w as f64 * h as f64 * 3.0);
        let psnr = if mse == 0.0 {
            f64::INFINITY
        } else {
            10.0 * (255.0_f64 * 255.0 / mse).log10()
        };

        let (p50, p95, p99, max_sz) = if sizes.is_empty() {
            (0, 0, 0, 0)
        } else {
            sizes.sort_unstable();
            let n = sizes.len();
            (
                sizes[n / 2],
                sizes[(n * 95) / 100],
                sizes[(n * 99) / 100],
                *sizes.last().unwrap(),
            )
        };

        let encoded = rep.stats.dirty_tiles.as_usize();
        let pct_of_dirty = |c: usize| {
            if encoded == 0 {
                0.0
            } else {
                c as f64 * 100.0 / encoded as f64
            }
        };
        let c444 = rep.stats.sub444_tiles.as_usize();
        let c420 = rep.stats.sub420_tiles.as_usize();
        let cp420 = rep.stats.packed420_tiles.as_usize();
        let craw = rep.stats.raw420_tiles.as_usize();

        let codec_note = match rep.switched_to {
            Some(next) => format!("SWITCH -> {next:?}"),
            None => format!(
                "{:?}{}",
                rep.active_codec,
                if opts.hw_available { "" } else { " [no-hw]" }
            ),
        };

        println!(
            "=== [#{frame_idx:02} {kind}] {name} ({w}x{h}, profile={:?}, codec={codec_note}) ===",
            cfg.power_profile,
        );
        println!(
            "  dirty: {:4}/{:4} ({:5.1}%) [diff={}, rir_step={}{}, moves={}] | dirty_rects: {}",
            encoded,
            total_tiles,
            encoded as f64 * 100.0 / total_tiles as f64,
            rep.diff_dirty,
            rep.rir_step,
            if rep.rir_idle { ", rir=IDLE" } else { "" },
            rep.copy_moves,
            dirty_rects.len(),
        );
        println!(
            "  modes: 4:4:4={:4} ({:5.1}%) | 4:2:0={:4} ({:5.1}%) | P420={:4} ({:5.1}%) | Raw420={:4} ({:5.1}%)",
            c444,
            pct_of_dirty(c444),
            c420,
            pct_of_dirty(c420),
            cp420,
            pct_of_dirty(cp420),
            craw,
            pct_of_dirty(craw),
        );
        println!(
            "  size (B): p50={p50}, p95={p95}, p99={p99}, max={max_sz} | entropy={:.1}%",
            rep.stats.incompressible_permille().as_u16() as f64 / 10.0,
        );
        println!(
            "  payload: {:.1} KB | wire: {:.1} KB ({} datagrams) | diff: {:.2} ms | enc: {:.2} ms | dec: {:.2} ms",
            rep.payload_bytes as f64 / 1024.0,
            rep.stats.wire_bytes as f64 / 1024.0,
            rep.stats.datagram_count,
            rep.diff_time.as_secs_f64() * 1000.0,
            rep.enc_time.as_secs_f64() * 1000.0,
            dec_time.as_secs_f64() * 1000.0,
        );
        println!("  quality: PSNR={psnr:.2} dB, max_channel_err={max_err}");

        if opts.save_outputs {
            let stem = Path::new(name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("frame");
            let dec_path = format!("decoded_{frame_idx:02}_{stem}.png");
            let diff_path = format!("diff_{frame_idx:02}_{stem}.png");

            let decoded_img = ImageBuffer::<Rgba<u8>, _>::from_fn(w as u32, h as u32, |x, y| {
                let off = (y as usize) * dst_stride + (x as usize) * 4;
                Rgba([
                    self.out_bgra[off + 2],
                    self.out_bgra[off + 1],
                    self.out_bgra[off],
                    255,
                ])
            });
            decoded_img.save(&dec_path).expect("save decoded PNG");

            let diff_img = ImageBuffer::<Rgba<u8>, _>::from_fn(w as u32, h as u32, |x, y| {
                let src_off = (y as usize * w as usize + x as usize) * 4;
                let dec_off = y as usize * dst_stride + x as usize * 4;

                let db = bgra[src_off].abs_diff(self.out_bgra[dec_off]);
                let dg = bgra[src_off + 1].abs_diff(self.out_bgra[dec_off + 1]);
                let dr = bgra[src_off + 2].abs_diff(self.out_bgra[dec_off + 2]);

                Rgba([
                    dr.saturating_mul(16),
                    dg.saturating_mul(16),
                    db.saturating_mul(16),
                    255,
                ])
            });
            diff_img.save(&diff_path).expect("save diff PNG");
            println!("  saved {dec_path} and {diff_path}");
        }

        totals.record_voxy(
            encoded,
            rep.payload_bytes,
            rep.stats.wire_bytes,
            rep.stats.datagram_count,
            rep.diff_time,
            rep.enc_time,
            dec_time,
            psnr,
        );
    }
}

fn load_bgra(path: &str) -> (Vec<u8>, u16, u16) {
    let img = image::open(path).expect("open image").to_rgba8();
    let (w, h) = img.dimensions();
    let mut bgra = Vec::with_capacity((w * h * 4) as usize);
    for px in img.pixels() {
        bgra.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }
    (
        bgra,
        u16::try_from(w).expect("width fits u16"),
        u16::try_from(h).expect("height fits u16"),
    )
}

fn run_frames<S: AsRef<str>>(
    frames: &[(S, Vec<u8>, u16, u16)],
    cfg: &VideoEncoderConfig,
    opts: &RunOptions,
) {
    let mut session: Option<StreamSession> = None;
    let mut epoch = MediaEpoch::new_masked(1);
    let mut totals = SequenceTotals::new();

    for (idx, (name, bgra, w, h)) in frames.iter().enumerate() {
        let need_reset = match &session {
            None => true,
            Some(s) => opts.independent_keyframes || !s.matches_resolution(*w, *h),
        };
        if need_reset {
            if session.is_some() {
                epoch = epoch.next();
            }
            session = Some(StreamSession::new(*w, *h, epoch, cfg));
        }
        session
            .as_mut()
            .unwrap()
            .process_frame(idx, name.as_ref(), bgra, cfg, opts, &mut totals);
    }

    totals.print_summary(opts.fps);
}

fn make_synthetic_ui_frame(w: usize, h: usize, cursor_x: usize, extra_line: bool) -> Vec<u8> {
    let mut ui = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let off = (y * w + x) * 4;
            let is_text = (y % 18) < 10 && (x % 9) < 5 && x > 240 && x < 1600 && y < 900;
            let is_typed =
                extra_line && (910..922).contains(&y) && (250..680).contains(&x) && (x % 8) < 5;
            let is_cursor = (908..926).contains(&y) && (cursor_x..cursor_x + 2).contains(&x);

            let (b, g, r) = if is_cursor {
                (255, 220, 120)
            } else if x < 220 {
                (38, 34, 32)
            } else if is_text || is_typed {
                (210, 215, 220)
            } else {
                (45, 43, 40)
            };
            ui[off..off + 4].copy_from_slice(&[b, g, r, 255]);
        }
    }
    ui
}

fn main() {
    let mut opts = RunOptions {
        profile: PowerProfile::Desktop,
        independent_keyframes: false,
        enable_rir: true,
        hw_available: true,
        save_outputs: false,
        fps: 60,
    };
    let mut paths = Vec::new();
    let mut args = env::args().skip(1);

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--desktop" => opts.profile = PowerProfile::Desktop,
            "--mobile" => opts.profile = PowerProfile::MobileBalanced,
            "--eco" => opts.profile = PowerProfile::MobileEco,
            "--keyframes" => opts.independent_keyframes = true,
            "--no-rir" => opts.enable_rir = false,
            "--no-hw" => opts.hw_available = false,
            "--save" => opts.save_outputs = true,
            "--fps" => {
                let raw = args.next().expect("expected value after --fps");
                opts.fps = raw.parse().expect("valid u32 fps");
            }
            _ => paths.push(arg),
        }
    }

    let cfg = VideoEncoderConfig::default_1080p60(opts.profile);

    if !paths.is_empty() {
        if paths.len() == 1 {
            opts.save_outputs = true;
        }
        let loaded: Vec<(String, Vec<u8>, u16, u16)> = paths
            .into_iter()
            .map(|p| {
                let (bgra, w, h) = load_bgra(&p);
                (p, bgra, w, h)
            })
            .collect();
        run_frames(&loaded, &cfg, &opts);
        return;
    }

    // 1. Синтетическая последовательность из 5 кадров 1080p (KEY -> курсор -> набор строки -> статика).
    let (w, h) = (1920u16, 1080u16);
    let ui_frames = vec![
        (
            "ui_0_keyframe",
            make_synthetic_ui_frame(w as usize, h as usize, 250, false),
            w,
            h,
        ),
        (
            "ui_1_cursor_move",
            make_synthetic_ui_frame(w as usize, h as usize, 310, false),
            w,
            h,
        ),
        (
            "ui_2_type_line",
            make_synthetic_ui_frame(w as usize, h as usize, 682, true),
            w,
            h,
        ),
        (
            "ui_3_static_rir",
            make_synthetic_ui_frame(w as usize, h as usize, 682, true),
            w,
            h,
        ),
        (
            "ui_4_static_rir",
            make_synthetic_ui_frame(w as usize, h as usize, 682, true),
            w,
            h,
        ),
    ];
    run_frames(&ui_frames, &cfg, &opts);

    println!();

    // 2. Белый шум 1080p (проверка раннего прерыва в H264Hw).
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut noise = vec![0u8; (w as usize) * (h as usize) * 4];
    for chunk in noise.chunks_exact_mut(4) {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        chunk[0] = state as u8;
        chunk[1] = (state >> 8) as u8;
        chunk[2] = (state >> 16) as u8;
        chunk[3] = 255;
    }
    let noise_frames = vec![("white_noise_1080p", noise, w, h)];
    run_frames(&noise_frames, &cfg, &opts);
}
