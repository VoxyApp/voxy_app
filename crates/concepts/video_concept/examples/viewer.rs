use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use video_concept::consts::{DATAGRAM_HEADER_BYTES, TILE_H, TILE_W};
use video_concept::control::{
    AdaptiveController, EarlyAbortReason, FrameEncodeStats, PowerProfile, VideoEncoderConfig,
};
use video_concept::format::{TileMode, VideoCodecId};
use video_concept::shadow::TileShadowBuffer;
use video_concept::tile::batch::{TileBatchIter, TileBatchWriter};
use video_concept::tile::codec::{VoxyTileDecoder, VoxyTileEncoder};
use video_concept::tile::diff::{copy_bgra_padded, diff_bgra_frames};
use video_concept::tile::rects::DirtyRect;
use video_concept::tile::{RirCursor, TileDirtyMask, TileGrid, TileScratch};
use video_concept::types::{FrameId, MediaEpoch, Millis, Pixels, Stride, TileCount, TileIndex};

// ─────────────────────────────────────────────────────────────────────────────
// OpenGL (glow) рендерер: 3 x R8 (Y, Co, Cg) + частичный tex_sub_image_2d + YCoCg->RGB
// ─────────────────────────────────────────────────────────────────────────────

const VERT_BODY: &str = r#"
out vec2 v_uv;
void main() {
    vec2 pos = vec2((gl_VertexID == 1) ? 3.0 : -1.0, (gl_VertexID == 2) ? 3.0 : -1.0);
    vec2 uv_gl = (pos + 1.0) * 0.5;
    v_uv = vec2(uv_gl.x, 1.0 - uv_gl.y);
    gl_Position = vec4(pos, 0.0, 1.0);
}
"#;

const FRAG_BODY: &str = r#"
in vec2 v_uv;
out vec4 frag_color;

uniform sampler2D u_tex_y;
uniform sampler2D u_tex_co;
uniform sampler2D u_tex_cg;
uniform vec2 u_uv_min;
uniform vec2 u_uv_max;

void main() {
    vec2 uv = mix(u_uv_min, u_uv_max, v_uv);
    float y  = texture(u_tex_y,  uv).r;
    float co = texture(u_tex_co, uv).r - (128.0 / 255.0);
    float cg = texture(u_tex_cg, uv).r - (128.0 / 255.0);

    float tmp = y - cg;
    vec3 rgb = clamp(vec3(tmp + co, y + cg, tmp - co), 0.0, 1.0);
    frag_color = vec4(rgb, 1.0);
}
"#;

#[derive(Default, Clone, Copy)]
struct GpuUploadStats {
    upload_time: Duration,
    uploaded_bytes: usize,
    uploaded_rects: usize,
    full_upload: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SplitOrientation {
    Horizontal,
    Vertical,
}

struct YCoCgGlRenderer {
    program: glow::Program,
    vao: glow::VertexArray,
    tex_y: glow::Texture,
    tex_co: glow::Texture,
    tex_cg: glow::Texture,
    loc_uv_min: Option<glow::UniformLocation>,
    loc_uv_max: Option<glow::UniformLocation>,
    tex_width: u16,
    tex_height: u16,
    linear_filter: bool,
}

impl YCoCgGlRenderer {
    fn new(gl: &glow::Context) -> Self {
        let header = if gl.version().is_embedded {
            "#version 300 es\nprecision highp float;\n"
        } else {
            "#version 330 core\n"
        };
        let vert_src = format!("{header}{VERT_BODY}");
        let frag_src = format!("{header}{FRAG_BODY}");

        unsafe {
            let program = gl.create_program().expect("create GL program");
            let vs = compile_shader(gl, glow::VERTEX_SHADER, &vert_src);
            let fs = compile_shader(gl, glow::FRAGMENT_SHADER, &frag_src);
            gl.attach_shader(program, vs);
            gl.attach_shader(program, fs);
            gl.link_program(program);
            assert!(
                gl.get_program_link_status(program),
                "GL link error: {}",
                gl.get_program_info_log(program)
            );
            gl.detach_shader(program, vs);
            gl.detach_shader(program, fs);
            gl.delete_shader(vs);
            gl.delete_shader(fs);

            gl.use_program(Some(program));
            if let Some(loc) = gl.get_uniform_location(program, "u_tex_y") {
                gl.uniform_1_i32(Some(&loc), 0);
            }
            if let Some(loc) = gl.get_uniform_location(program, "u_tex_co") {
                gl.uniform_1_i32(Some(&loc), 1);
            }
            if let Some(loc) = gl.get_uniform_location(program, "u_tex_cg") {
                gl.uniform_1_i32(Some(&loc), 2);
            }
            let loc_uv_min = gl.get_uniform_location(program, "u_uv_min");
            let loc_uv_max = gl.get_uniform_location(program, "u_uv_max");
            gl.use_program(None);

            let vao = gl.create_vertex_array().expect("create VAO");
            let tex_y = create_r8_texture(gl);
            let tex_co = create_r8_texture(gl);
            let tex_cg = create_r8_texture(gl);

            Self {
                program,
                vao,
                tex_y,
                tex_co,
                tex_cg,
                loc_uv_min,
                loc_uv_max,
                tex_width: 0,
                tex_height: 0,
                linear_filter: true,
            }
        }
    }

    fn ensure_size_and_filter(&mut self, gl: &glow::Context, w: u16, h: u16, linear: bool) -> bool {
        let mut recreated = false;
        let filter = if linear {
            glow::LINEAR as i32
        } else {
            glow::NEAREST as i32
        };

        unsafe {
            if self.tex_width != w || self.tex_height != h {
                gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
                for tex in [self.tex_y, self.tex_co, self.tex_cg] {
                    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        glow::R8 as i32,
                        w as i32,
                        h as i32,
                        0,
                        glow::RED,
                        glow::UNSIGNED_BYTE,
                        glow::PixelUnpackData::Slice(None),
                    );
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, filter);
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, filter);
                }
                gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
                self.tex_width = w;
                self.tex_height = h;
                self.linear_filter = linear;
                recreated = true;
            } else if self.linear_filter != linear {
                for tex in [self.tex_y, self.tex_co, self.tex_cg] {
                    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, filter);
                    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, filter);
                }
                self.linear_filter = linear;
            }
        }
        recreated
    }

    fn upload(
        &mut self,
        gl: &glow::Context,
        shadow: &TileShadowBuffer,
        rects: &[DirtyRect],
        force_full: bool,
        linear: bool,
    ) -> GpuUploadStats {
        let pw = shadow.grid.padded_width.as_u16();
        let ph = shadow.grid.padded_height.as_u16();
        let recreated = self.ensure_size_and_filter(gl, pw, ph, linear);
        let do_full = force_full || recreated;

        if !do_full && rects.is_empty() {
            return GpuUploadStats::default();
        }

        let t0 = Instant::now();
        let stride = shadow.stride_bytes();
        let y_plane: &[u8] = &shadow.y_plane[..];
        let co_plane: &[u8] = &shadow.co_plane[..];
        let cg_plane: &[u8] = &shadow.cg_plane[..];
        let mut uploaded_bytes = 0usize;
        let uploaded_rects;

        unsafe {
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);

            if do_full {
                gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
                for (tex, plane) in [
                    (self.tex_y, y_plane),
                    (self.tex_co, co_plane),
                    (self.tex_cg, cg_plane),
                ] {
                    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                    gl.tex_sub_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        0,
                        0,
                        pw as i32,
                        ph as i32,
                        glow::RED,
                        glow::UNSIGNED_BYTE,
                        glow::PixelUnpackData::Slice(Some(plane)),
                    );
                }
                uploaded_bytes = pw as usize * ph as usize * 3;
                uploaded_rects = 1;
            } else {
                gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, stride as i32);
                for r in rects {
                    let rx = r.x.as_u16() as usize;
                    let ry = r.y.as_u16() as usize;
                    let rw = r.width.as_u16() as usize;
                    let rh = r.height.as_u16() as usize;
                    let off = ry * stride + rx;

                    for (tex, plane) in [
                        (self.tex_y, y_plane),
                        (self.tex_co, co_plane),
                        (self.tex_cg, cg_plane),
                    ] {
                        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                        gl.tex_sub_image_2d(
                            glow::TEXTURE_2D,
                            0,
                            rx as i32,
                            ry as i32,
                            rw as i32,
                            rh as i32,
                            glow::RED,
                            glow::UNSIGNED_BYTE,
                            glow::PixelUnpackData::Slice(Some(&plane[off..])),
                        );
                    }
                    uploaded_bytes += rw * rh * 3;
                }
                uploaded_rects = rects.len();
            }

            gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
        }

        GpuUploadStats {
            upload_time: t0.elapsed(),
            uploaded_bytes,
            uploaded_rects,
            full_upload: do_full,
        }
    }

    fn draw(
        &self,
        gl: &glow::Context,
        src_w: u16,
        src_h: u16,
        uv_min: [f32; 2],
        uv_max: [f32; 2],
        scissor: Option<(i32, i32, i32, i32)>,
    ) {
        if self.tex_width == 0 || self.tex_height == 0 {
            return;
        }
        let scale_x = (src_w as f32 / self.tex_width as f32).clamp(0.0, 1.0);
        let scale_y = (src_h as f32 / self.tex_height as f32).clamp(0.0, 1.0);
        let min_x = uv_min[0].clamp(0.0, 1.0) * scale_x;
        let min_y = uv_min[1].clamp(0.0, 1.0) * scale_y;
        let max_x = uv_max[0].clamp(0.0, 1.0) * scale_x;
        let max_y = uv_max[1].clamp(0.0, 1.0) * scale_y;

        unsafe {
            let was_srgb = gl.is_enabled(glow::FRAMEBUFFER_SRGB);
            if was_srgb {
                gl.disable(glow::FRAMEBUFFER_SRGB);
            }
            let was_blend = gl.is_enabled(glow::BLEND);
            if was_blend {
                gl.disable(glow::BLEND);
            }

            let was_scissor = gl.is_enabled(glow::SCISSOR_TEST);
            let mut prev_scissor = [0i32; 4];
            if was_scissor {
                gl.get_parameter_i32_slice(glow::SCISSOR_BOX, &mut prev_scissor);
            }

            let mut applied_scissor = false;
            if let Some((sx, sy, sw, sh)) = scissor {
                if sw > 0 && sh > 0 {
                    gl.enable(glow::SCISSOR_TEST);
                    gl.scissor(sx, sy, sw, sh);
                    applied_scissor = true;
                } else {
                    if was_blend {
                        gl.enable(glow::BLEND);
                    }
                    if was_srgb {
                        gl.enable(glow::FRAMEBUFFER_SRGB);
                    }
                    return;
                }
            }

            gl.use_program(Some(self.program));
            if let Some(loc) = self.loc_uv_min.as_ref() {
                gl.uniform_2_f32(Some(loc), min_x, min_y);
            }
            if let Some(loc) = self.loc_uv_max.as_ref() {
                gl.uniform_2_f32(Some(loc), max_x, max_y);
            }

            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.tex_y));
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.tex_co));
            gl.active_texture(glow::TEXTURE2);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.tex_cg));

            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            gl.bind_vertex_array(None);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.use_program(None);

            if applied_scissor {
                if was_scissor {
                    gl.scissor(
                        prev_scissor[0],
                        prev_scissor[1],
                        prev_scissor[2],
                        prev_scissor[3],
                    );
                } else {
                    gl.disable(glow::SCISSOR_TEST);
                }
            }
            if was_blend {
                gl.enable(glow::BLEND);
            }
            if was_srgb {
                gl.enable(glow::FRAMEBUFFER_SRGB);
            }
        }
    }

    fn destroy(&self, gl: &glow::Context) {
        unsafe {
            gl.delete_texture(self.tex_y);
            gl.delete_texture(self.tex_co);
            gl.delete_texture(self.tex_cg);
            gl.delete_vertex_array(self.vao);
            gl.delete_program(self.program);
        }
    }
}

unsafe fn compile_shader(gl: &glow::Context, kind: u32, src: &str) -> glow::Shader {
    unsafe {
        let shader = gl.create_shader(kind).expect("create shader");
        gl.shader_source(shader, src);
        gl.compile_shader(shader);
        assert!(
            gl.get_shader_compile_status(shader),
            "GL shader compile error: {}",
            gl.get_shader_info_log(shader)
        );
        shader
    }
}

unsafe fn create_r8_texture(gl: &glow::Context) -> glow::Texture {
    unsafe {
        let tex = gl.create_texture().expect("create texture");
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_WRAP_S,
            glow::CLAMP_TO_EDGE as i32,
        );
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_WRAP_T,
            glow::CLAMP_TO_EDGE as i32,
        );
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_MIN_FILTER,
            glow::LINEAR as i32,
        );
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_MAG_FILTER,
            glow::LINEAR as i32,
        );
        tex
    }
}

struct SharedGpuFrame {
    renderer: Option<YCoCgGlRenderer>,
    shadow: TileShadowBuffer,
    src_width: u16,
    src_height: u16,
    pending_rects: Vec<DirtyRect>,
    needs_full_upload: bool,
    linear_filter: bool,
    last_upload: GpuUploadStats,
}

struct LoadedImage {
    name: String,
    width: u16,
    height: u16,
    bgra: Vec<u8>,
}

fn height_group_label(height: u16) -> String {
    match height {
        720 => "720p (720)".to_string(),
        1080 => "1080p (1080)".to_string(),
        1440 => "2K (1440)".to_string(),
        2160 => "4K (2160)".to_string(),
        other => format!("{other}p"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SimMode {
    Paused,
    CursorTyping,
    MovingBox,
    StaticRir,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CompareMode {
    Single,
    SideBySide,
    SplitWipe,
}

#[derive(Clone)]
struct FrameMetrics {
    frame_number: u64,
    is_keyframe: bool,
    diff_dirty: u16,
    rir_step: u16,
    rir_idle: bool,
    stats: FrameEncodeStats,
    active_codec: VideoCodecId,
    early_abort: Option<EarlyAbortReason>,
    hw_bypassed: bool,
    diff_time: Duration,
    enc_time: Duration,
    dec_time: Duration,
    dirty_rects: Vec<DirtyRect>,
}

impl Default for FrameMetrics {
    fn default() -> Self {
        Self {
            frame_number: 0,
            is_keyframe: false,
            diff_dirty: 0,
            rir_step: 0,
            rir_idle: false,
            stats: FrameEncodeStats::new(),
            active_codec: VideoCodecId::VoxyTile,
            early_abort: None,
            hw_bypassed: false,
            diff_time: Duration::ZERO,
            enc_time: Duration::ZERO,
            dec_time: Duration::ZERO,
            dirty_rects: Vec::new(),
        }
    }
}

struct PipelineState {
    width: u16,
    height: u16,
    grid: TileGrid,
    dst_stride: Stride,
    work_bgra: Vec<u8>,
    prev_padded: Vec<u8>,
    curr_padded: Vec<u8>,
    mask: TileDirtyMask,
    rir: RirCursor,
    adaptive: AdaptiveController,
    enc_scratch: Box<TileScratch>,
    dec_scratch: Box<TileScratch>,
    datagram_buf: Vec<u8>,
    tile_modes: Vec<TileMode>,
    epoch: MediaEpoch,
    frame_id: FrameId,
    has_prev: bool,
    sim_tick: u64,
    metrics: FrameMetrics,
}

impl PipelineState {
    fn new(w: u16, h: u16, epoch: MediaEpoch, cfg: &VideoEncoderConfig) -> Self {
        let grid = TileGrid::from_dimensions(Pixels(w), Pixels(h)).expect("valid dimensions");
        let dst_stride = Stride(grid.padded_width.as_u16() * 4);
        let padded_len = grid.padded_height.as_usize() * dst_stride.as_usize();
        let total = grid.total_tiles.as_usize();

        Self {
            width: w,
            height: h,
            grid,
            dst_stride,
            work_bgra: vec![0u8; w as usize * h as usize * 4],
            prev_padded: vec![0u8; padded_len],
            curr_padded: vec![0u8; padded_len],
            mask: TileDirtyMask::new(),
            rir: RirCursor::new(),
            adaptive: AdaptiveController::new(VideoCodecId::VoxyTile, epoch),
            enc_scratch: TileScratch::new_boxed(),
            dec_scratch: TileScratch::new_boxed(),
            datagram_buf: vec![0u8; cfg.max_datagram_payload()],
            tile_modes: vec![TileMode::Sub444; total],
            epoch,
            frame_id: FrameId::new_masked(0),
            has_prev: false,
            sim_tick: 0,
            metrics: FrameMetrics::default(),
        }
    }
}

struct ViewerApp {
    images: Vec<LoadedImage>,
    selected_idx: usize,
    profile: PowerProfile,
    hw_available: bool,
    force_420: bool,
    enable_rir: bool,
    sim_mode: SimMode,
    sim_fps: u32,
    compare_mode: CompareMode,
    split_orientation: SplitOrientation,
    wipe_pos: f32,
    dragging_wipe: bool,
    zoom: f32,
    pan_px: egui::Vec2,
    show_diff_x8: bool,
    show_dirty_rects: bool,
    show_mode_heatmap: bool,
    linear_filter: bool,
    last_sim_step: Instant,
    pipeline: PipelineState,
    shared_gpu: Arc<Mutex<SharedGpuFrame>>,
    orig_tex: Option<egui::TextureHandle>,
    diff_tex: Option<egui::TextureHandle>,
    compare_dirty: bool,
}

impl ViewerApp {
    fn new(cc: &eframe::CreationContext<'_>, images: Vec<LoadedImage>) -> Self {
        let gl = cc
            .gl
            .as_ref()
            .expect("Viewer requires eframe::Renderer::Glow");
        let renderer = YCoCgGlRenderer::new(gl);

        let profile = PowerProfile::MobileBalanced;
        let cfg = VideoEncoderConfig::default_1080p60(profile);
        let first = &images[0];
        let epoch = MediaEpoch::new_masked(1);
        let pipeline = PipelineState::new(first.width, first.height, epoch, &cfg);
        let shadow = TileShadowBuffer::new(pipeline.grid, epoch).expect("shadow buffer");

        let shared_gpu = Arc::new(Mutex::new(SharedGpuFrame {
            renderer: Some(renderer),
            shadow,
            src_width: first.width,
            src_height: first.height,
            pending_rects: Vec::new(),
            needs_full_upload: true,
            linear_filter: true,
            last_upload: GpuUploadStats::default(),
        }));

        let mut app = Self {
            images,
            selected_idx: 0,
            profile,
            hw_available: false,
            force_420: false,
            enable_rir: true,
            sim_mode: SimMode::Paused,
            sim_fps: 60,
            compare_mode: CompareMode::Single,
            split_orientation: SplitOrientation::Horizontal,
            wipe_pos: 0.5,
            dragging_wipe: false,
            zoom: 1.0,
            pan_px: egui::Vec2::ZERO,
            show_diff_x8: false,
            show_dirty_rects: true,
            show_mode_heatmap: false,
            linear_filter: true,
            last_sim_step: Instant::now(),
            pipeline,
            shared_gpu,
            orig_tex: None,
            diff_tex: None,
            compare_dirty: true,
        };
        app.encode_and_decode_frame(true);
        app
    }

    fn reset_camera(&mut self) {
        self.zoom = 1.0;
        self.pan_px = egui::Vec2::ZERO;
    }

    fn select_image(&mut self, idx: usize) {
        if idx >= self.images.len() {
            return;
        }
        self.selected_idx = idx;
        let img = &self.images[idx];
        let cfg = VideoEncoderConfig::default_1080p60(self.profile);

        if img.width != self.pipeline.width || img.height != self.pipeline.height {
            let next_epoch = self.pipeline.epoch.next();
            self.pipeline = PipelineState::new(img.width, img.height, next_epoch, &cfg);
            let mut gpu = self.shared_gpu.lock().unwrap();
            gpu.shadow = TileShadowBuffer::new(self.pipeline.grid, next_epoch).unwrap();
            gpu.src_width = img.width;
            gpu.src_height = img.height;
            gpu.needs_full_upload = true;
            gpu.pending_rects.clear();
            self.orig_tex = None;
            self.diff_tex = None;
        } else {
            self.pipeline.adaptive =
                AdaptiveController::new(VideoCodecId::VoxyTile, self.pipeline.epoch);
            self.pipeline.has_prev = false;
        }
        self.pipeline.sim_tick = 0;
        self.reset_camera();
        self.encode_and_decode_frame(true);
    }

    fn sync_compare_textures(&mut self, ctx: &egui::Context) {
        let need_orig = self.compare_mode != CompareMode::Single || self.show_diff_x8;
        let need_diff = self.show_diff_x8;
        if (!need_orig && !need_diff) || !self.compare_dirty {
            return;
        }

        let w = self.pipeline.width as usize;
        let h = self.pipeline.height as usize;
        let filter = if self.linear_filter {
            egui::TextureOptions::LINEAR
        } else {
            egui::TextureOptions::NEAREST
        };

        if need_orig {
            let mut rgba = vec![0u8; w * h * 4];
            for i in 0..(w * h) {
                let s = i * 4;
                rgba[s] = self.pipeline.work_bgra[s + 2];
                rgba[s + 1] = self.pipeline.work_bgra[s + 1];
                rgba[s + 2] = self.pipeline.work_bgra[s];
                rgba[s + 3] = 255;
            }
            let image = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
            if let Some(tex) = &mut self.orig_tex {
                tex.set(image, filter);
            } else {
                self.orig_tex = Some(ctx.load_texture("orig_frame", image, filter));
            }
        }

        if need_diff {
            let gpu = self.shared_gpu.lock().unwrap();
            let stride = gpu.shadow.stride_bytes();
            let mut diff_rgba = vec![0u8; w * h * 4];
            for y in 0..h {
                let row_off = y * stride;
                for x in 0..w {
                    let p = y * w * 4 + x * 4;
                    let orig_r = self.pipeline.work_bgra[p + 2] as i32;
                    let orig_g = self.pipeline.work_bgra[p + 1] as i32;
                    let orig_b = self.pipeline.work_bgra[p] as i32;

                    let y_v = gpu.shadow.y_plane[row_off + x] as i32;
                    let co_v = gpu.shadow.co_plane[row_off + x] as i32 - 128;
                    let cg_v = gpu.shadow.cg_plane[row_off + x] as i32 - 128;
                    let tmp = y_v - cg_v;
                    let dec_r = (tmp + co_v).clamp(0, 255);
                    let dec_g = (y_v + cg_v).clamp(0, 255);
                    let dec_b = (tmp - co_v).clamp(0, 255);

                    diff_rgba[p] = ((orig_r - dec_r).abs() * 8).min(255) as u8;
                    diff_rgba[p + 1] = ((orig_g - dec_g).abs() * 8).min(255) as u8;
                    diff_rgba[p + 2] = ((orig_b - dec_b).abs() * 8).min(255) as u8;
                    diff_rgba[p + 3] = 255;
                }
            }
            drop(gpu);
            let image = egui::ColorImage::from_rgba_unmultiplied([w, h], &diff_rgba);
            if let Some(tex) = &mut self.diff_tex {
                tex.set(image, filter);
            } else {
                self.diff_tex = Some(ctx.load_texture("diff_x8_frame", image, filter));
            }
        }

        self.compare_dirty = false;
    }

    fn encode_and_decode_frame(&mut self, force_keyframe: bool) {
        let cfg = VideoEncoderConfig::default_1080p60(self.profile);
        let img = &self.images[self.selected_idx];
        let w = img.width as usize;
        let h = img.height as usize;

        self.pipeline.work_bgra.copy_from_slice(&img.bgra);
        apply_sim_overlay(
            &mut self.pipeline.work_bgra,
            w,
            h,
            self.sim_mode,
            self.pipeline.sim_tick,
        );

        copy_bgra_padded(
            &self.pipeline.work_bgra,
            Pixels(img.width),
            Pixels(img.height),
            Stride(img.width * 4),
            &mut self.pipeline.curr_padded,
            self.pipeline.dst_stride,
            self.pipeline.grid,
        );

        let is_keyframe = force_keyframe || !self.pipeline.has_prev;
        let dt = Millis(1000u32.div_ceil(self.sim_fps.max(1)));

        if is_keyframe {
            self.pipeline.adaptive =
                AdaptiveController::new(VideoCodecId::VoxyTile, self.pipeline.epoch);
        }

        if !is_keyframe
            && self.hw_available
            && self.pipeline.adaptive.active_codec == VideoCodecId::H264Hw
        {
            let t_diff = Instant::now();
            diff_bgra_frames(
                &self.pipeline.prev_padded,
                &self.pipeline.curr_padded,
                self.pipeline.dst_stride,
                self.pipeline.grid,
                &mut self.pipeline.mask,
            );
            let diff_time = t_diff.elapsed();
            let diff_dirty = self.pipeline.mask.dirty_count();

            let mut stats = FrameEncodeStats::new();
            stats.dirty_tiles = diff_dirty;
            self.pipeline.adaptive.evaluate(
                self.pipeline.grid.total_tiles,
                stats,
                dt,
                self.profile,
                true,
            );

            self.pipeline.metrics = FrameMetrics {
                frame_number: self.pipeline.metrics.frame_number + 1,
                is_keyframe: false,
                diff_dirty: diff_dirty.as_u16(),
                rir_step: 0,
                rir_idle: self.pipeline.rir.is_idle(),
                stats,
                active_codec: self.pipeline.adaptive.active_codec,
                early_abort: None,
                hw_bypassed: true,
                diff_time,
                enc_time: Duration::ZERO,
                dec_time: Duration::ZERO,
                dirty_rects: Vec::new(),
            };
            std::mem::swap(
                &mut self.pipeline.prev_padded,
                &mut self.pipeline.curr_padded,
            );
            self.compare_dirty = true;
            return;
        }

        let mut diff_time = Duration::ZERO;
        let diff_dirty: u16;
        let rir_step: u16;

        if is_keyframe {
            self.pipeline.mask.clear();
            for i in 0..self.pipeline.grid.total_tiles.as_u16() {
                self.pipeline.mask.set(TileIndex(i));
            }
            self.pipeline.rir = RirCursor::new();
            self.pipeline.rir.on_activity(self.pipeline.grid);
            diff_dirty = self.pipeline.grid.total_tiles.as_u16();
            rir_step = 0;
        } else {
            let t_diff = Instant::now();
            diff_bgra_frames(
                &self.pipeline.prev_padded,
                &self.pipeline.curr_padded,
                self.pipeline.dst_stride,
                self.pipeline.grid,
                &mut self.pipeline.mask,
            );
            diff_time = t_diff.elapsed();
            diff_dirty = self.pipeline.mask.dirty_count().as_u16();

            if diff_dirty > 0 {
                self.pipeline.rir.on_activity(self.pipeline.grid);
            }

            if self.enable_rir {
                let budget = TileCount(
                    self.pipeline
                        .grid
                        .total_tiles
                        .as_u16()
                        .div_ceil(cfg.rir_divisor),
                );
                rir_step = self
                    .pipeline
                    .rir
                    .mark_batch(
                        self.pipeline.grid,
                        budget,
                        self.profile.rir_idle_silence(),
                        &mut self.pipeline.mask,
                    )
                    .as_u16();
            } else {
                rir_step = 0;
            }
        }

        self.pipeline.frame_id = self.pipeline.frame_id.next();
        let frame_id = self.pipeline.frame_id;
        let epoch = self.pipeline.epoch;
        let max_tile_payload = cfg.max_tile_payload();
        let prefer_packed = self.profile.prefer_packed_over_raw();
        let planned_dirty = self.pipeline.mask.dirty_count();

        let mut stats = FrameEncodeStats::new();
        let mut enc_time = Duration::ZERO;
        let mut dec_time = Duration::ZERO;
        let mut early_abort: Option<EarlyAbortReason> = None;

        let mut gpu = self.shared_gpu.lock().unwrap();
        if is_keyframe {
            gpu.shadow.reset_epoch(epoch);
        }

        let mut batch = TileBatchWriter::new(&mut self.pipeline.datagram_buf);

        for idx in self.pipeline.mask.iter_dirty() {
            let coord = self.pipeline.grid.index_to_coord(idx).unwrap();
            let t_enc = Instant::now();
            let enc = VoxyTileEncoder::encode_tile(
                &self.pipeline.curr_padded,
                self.pipeline.dst_stride,
                self.pipeline.grid,
                coord,
                frame_id,
                epoch,
                max_tile_payload,
                self.force_420,
                prefer_packed,
                &mut self.pipeline.enc_scratch,
            )
            .expect("MTU fits 32x16 tile");
            enc_time += t_enc.elapsed();

            stats.record_tile(enc.subheader.mode);
            self.pipeline.tile_modes[idx.as_usize()] = enc.subheader.mode;

            let payload = &self.pipeline.enc_scratch.compressed[..enc.payload_len];
            if !batch.try_push(enc.subheader, payload) {
                flush_batch(
                    &mut batch,
                    &mut stats,
                    &mut gpu.shadow,
                    &mut self.pipeline.dec_scratch,
                    &mut dec_time,
                );
                assert!(batch.try_push(enc.subheader, payload));
            }

            if let Some(reason) = self.pipeline.adaptive.check_early_abort(
                planned_dirty,
                stats,
                self.profile,
                self.hw_available,
            ) {
                early_abort = Some(reason);
                break;
            }
        }

        if let Some(reason) = early_abort {
            self.pipeline.adaptive.abort_to_hw();
            gpu.shadow.clear_dirty();
            self.pipeline.metrics = FrameMetrics {
                frame_number: self.pipeline.metrics.frame_number + 1,
                is_keyframe,
                diff_dirty,
                rir_step,
                rir_idle: self.pipeline.rir.is_idle(),
                stats,
                active_codec: self.pipeline.adaptive.active_codec,
                early_abort: Some(reason),
                hw_bypassed: false,
                diff_time,
                enc_time,
                dec_time,
                dirty_rects: Vec::new(),
            };
            std::mem::swap(
                &mut self.pipeline.prev_padded,
                &mut self.pipeline.curr_padded,
            );
            self.pipeline.has_prev = true;
            self.compare_dirty = true;
            return;
        }

        flush_batch(
            &mut batch,
            &mut stats,
            &mut gpu.shadow,
            &mut self.pipeline.dec_scratch,
            &mut dec_time,
        );

        let rect_list = gpu.shadow.dirty_rects();
        let rects_vec: Vec<DirtyRect> = rect_list.as_slice().to_vec();
        gpu.shadow.clear_dirty();

        if is_keyframe {
            gpu.needs_full_upload = true;
            gpu.pending_rects.clear();
        } else {
            gpu.pending_rects.extend_from_slice(&rects_vec);
        }
        gpu.linear_filter = self.linear_filter;

        self.pipeline.adaptive.evaluate(
            self.pipeline.grid.total_tiles,
            stats,
            dt,
            self.profile,
            self.hw_available,
        );

        self.pipeline.metrics = FrameMetrics {
            frame_number: self.pipeline.metrics.frame_number + 1,
            is_keyframe,
            diff_dirty,
            rir_step,
            rir_idle: self.pipeline.rir.is_idle(),
            stats,
            active_codec: self.pipeline.adaptive.active_codec,
            early_abort: None,
            hw_bypassed: false,
            diff_time,
            enc_time,
            dec_time,
            dirty_rects: rects_vec,
        };

        std::mem::swap(
            &mut self.pipeline.prev_padded,
            &mut self.pipeline.curr_padded,
        );
        self.pipeline.has_prev = true;
        self.compare_dirty = true;
    }

    fn tick_logic(&mut self, ctx: &egui::Context) {
        if self.sim_mode != SimMode::Paused {
            let step_interval = Duration::from_secs_f64(1.0 / self.sim_fps.max(1) as f64);
            if self.last_sim_step.elapsed() >= step_interval {
                self.last_sim_step = Instant::now();
                self.pipeline.sim_tick = self.pipeline.sim_tick.wrapping_add(1);
                self.encode_and_decode_frame(false);
            }
            ctx.request_repaint_after(Duration::from_millis(8));
        }
    }

    fn effective_scale(&self, viewport: egui::Rect, zoom: f32) -> f32 {
        let src_w = self.pipeline.width as f32;
        let src_h = self.pipeline.height as f32;
        let fit = (viewport.width() / src_w)
            .min(viewport.height() / src_h)
            .max(0.05);
        (fit * zoom).clamp(0.05, 32.0)
    }

    fn compute_src_rect(&self, viewport: egui::Rect, zoom: f32) -> egui::Rect {
        let src_w = self.pipeline.width as f32;
        let src_h = self.pipeline.height as f32;
        let eff = self.effective_scale(viewport, zoom);
        let view_w = (viewport.width() / eff).min(src_w);
        let view_h = (viewport.height() / eff).min(src_h);

        let cx = (src_w * 0.5 + self.pan_px.x)
            .clamp(view_w * 0.5, (src_w - view_w * 0.5).max(view_w * 0.5));
        let cy = (src_h * 0.5 + self.pan_px.y)
            .clamp(view_h * 0.5, (src_h - view_h * 0.5).max(view_h * 0.5));
        egui::Rect::from_center_size(egui::pos2(cx, cy), egui::vec2(view_w, view_h))
    }

    fn src_to_uv(&self, src_rect: egui::Rect) -> egui::Rect {
        let w = self.pipeline.width as f32;
        let h = self.pipeline.height as f32;
        egui::Rect::from_min_max(
            egui::pos2(
                (src_rect.min.x / w).clamp(0.0, 1.0),
                (src_rect.min.y / h).clamp(0.0, 1.0),
            ),
            egui::pos2(
                (src_rect.max.x / w).clamp(0.0, 1.0),
                (src_rect.max.y / h).clamp(0.0, 1.0),
            ),
        )
    }

    fn clip_uv(
        &self,
        dst_rect: egui::Rect,
        clip_rect: egui::Rect,
        src_rect: egui::Rect,
    ) -> egui::Rect {
        let uv = self.src_to_uv(src_rect);
        let tx0 = ((clip_rect.min.x - dst_rect.min.x) / dst_rect.width().max(1.0)).clamp(0.0, 1.0);
        let tx1 = ((clip_rect.max.x - dst_rect.min.x) / dst_rect.width().max(1.0)).clamp(0.0, 1.0);
        let ty0 = ((clip_rect.min.y - dst_rect.min.y) / dst_rect.height().max(1.0)).clamp(0.0, 1.0);
        let ty1 = ((clip_rect.max.y - dst_rect.min.y) / dst_rect.height().max(1.0)).clamp(0.0, 1.0);
        egui::Rect::from_min_max(
            egui::pos2(
                egui::lerp(uv.min.x..=uv.max.x, tx0),
                egui::lerp(uv.min.y..=uv.max.y, ty0),
            ),
            egui::pos2(
                egui::lerp(uv.min.x..=uv.max.x, tx1),
                egui::lerp(uv.min.y..=uv.max.y, ty1),
            ),
        )
    }

    fn fit_dst_rect_in_viewport(&self, viewport: egui::Rect, src_rect: egui::Rect) -> egui::Rect {
        let aspect = src_rect.width() / src_rect.height().max(1.0);
        let vp_aspect = viewport.width() / viewport.height().max(1.0);
        let (dw, dh) = if vp_aspect > aspect {
            (viewport.height() * aspect, viewport.height())
        } else {
            (viewport.width(), viewport.width() / aspect.max(0.001))
        };
        egui::Rect::from_center_size(viewport.center(), egui::vec2(dw, dh))
    }

    fn handle_camera_input(&mut self, ui: &egui::Ui, viewport: egui::Rect) {
        let pointer = ui.input(|i| i.pointer.clone());
        let mods = ui.input(|i| i.modifiers);
        let scroll_delta = ui.input(|i| i.smooth_scroll_delta.y);
        let hover_pos = pointer.hover_pos();

        if hover_pos.is_some_and(|p| viewport.contains(p)) && scroll_delta.abs() > 0.0 {
            let old_zoom = self.zoom;
            let old_src = self.compute_src_rect(viewport, old_zoom);
            let old_dst = self.fit_dst_rect_in_viewport(viewport, old_src);
            let factor = (1.0 + scroll_delta * 0.0015).clamp(0.6, 1.6);
            let new_zoom = (old_zoom * factor).clamp(0.25, 24.0);

            if let Some(pos) = hover_pos {
                let u = ((pos.x - old_dst.min.x) / old_dst.width().max(1.0)).clamp(0.0, 1.0);
                let v = ((pos.y - old_dst.min.y) / old_dst.height().max(1.0)).clamp(0.0, 1.0);
                let anchor_x = old_src.min.x + u * old_src.width();
                let anchor_y = old_src.min.y + v * old_src.height();

                let new_src_probe = self.compute_src_rect(viewport, new_zoom);
                let src_w = self.pipeline.width as f32;
                let src_h = self.pipeline.height as f32;
                let target_cx = anchor_x - (u - 0.5) * new_src_probe.width();
                let target_cy = anchor_y - (v - 0.5) * new_src_probe.height();
                self.pan_px = egui::vec2(target_cx - src_w * 0.5, target_cy - src_h * 0.5);
            }
            self.zoom = new_zoom;
        }

        let pan_drag = pointer.button_down(egui::PointerButton::Middle)
            || (pointer.button_down(egui::PointerButton::Primary)
                && mods.shift
                && !self.dragging_wipe);
        if pan_drag {
            let src_rect = self.compute_src_rect(viewport, self.zoom);
            let dst_rect = self.fit_dst_rect_in_viewport(viewport, src_rect);
            let eff = dst_rect.width() / src_rect.width().max(1.0);
            let delta = pointer.delta();
            self.pan_px.x -= delta.x / eff.max(0.05);
            self.pan_px.y -= delta.y / eff.max(0.05);
        }
    }

    fn draw_original_clipped(
        &self,
        ui: &mut egui::Ui,
        dst_rect: egui::Rect,
        clip_rect: egui::Rect,
        src_rect: egui::Rect,
        tag: &str,
    ) {
        let painter = ui.painter_at(clip_rect);
        painter.rect_filled(clip_rect, 0.0, egui::Color32::from_rgb(18, 18, 22));
        if let Some(tex) = &self.orig_tex {
            let clipped_uv = self.clip_uv(dst_rect, clip_rect, src_rect);
            painter.image(tex.id(), clip_rect, clipped_uv, egui::Color32::WHITE);
        }
        draw_tag(&painter, clip_rect, tag);
    }

    fn draw_decoded_clipped(
        &self,
        ui: &mut egui::Ui,
        dst_rect: egui::Rect,
        clip_rect: egui::Rect,
        src_rect: egui::Rect,
        scissor_to_clip: bool,
        show_rects: bool,
        show_heat: bool,
    ) {
        let uv = self.src_to_uv(src_rect);

        if self.show_diff_x8 {
            let painter = ui.painter_at(clip_rect);
            painter.rect_filled(clip_rect, 0.0, egui::Color32::BLACK);
            if let Some(tex) = &self.diff_tex {
                let clipped_uv = self.clip_uv(dst_rect, clip_rect, src_rect);
                painter.image(tex.id(), clip_rect, clipped_uv, egui::Color32::WHITE);
            }
            draw_tag(&painter, clip_rect, "Diff x8");
            return;
        }

        let scissor = if scissor_to_clip {
            let ppp = ui.ctx().pixels_per_point();
            let raw_x = (clip_rect.min.x * ppp).round() as i32;
            let raw_w = (clip_rect.width() * ppp).round() as i32;
            let raw_h = (clip_rect.height() * ppp).round() as i32;
            let screen_h_px = ui.input(|i| {
                i.raw
                    .screen_rect
                    .map(|r| r.height() * ppp)
                    .unwrap_or(ui.ctx().content_rect().height() * ppp)
            });
            let raw_y = (screen_h_px - clip_rect.max.y * ppp).round() as i32;

            let x0 = raw_x.max(0);
            let y0 = raw_y.max(0);
            let x1 = (raw_x + raw_w).max(x0);
            let y1 = (raw_y + raw_h).max(y0);
            Some((x0, y0, x1 - x0, y1 - y0))
        } else {
            None
        };

        let uv_min = [uv.min.x, uv.min.y];
        let uv_max = [uv.max.x, uv.max.y];
        let shared = Arc::clone(&self.shared_gpu);
        let cb = egui::PaintCallback {
            rect: dst_rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |_info, painter| {
                let gl = painter.gl();
                let mut state = shared.lock().unwrap();
                let linear = state.linear_filter;
                let force_full = state.needs_full_upload;
                let pending = std::mem::take(&mut state.pending_rects);
                state.needs_full_upload = false;

                let (src_w, src_h) = (state.src_width, state.src_height);
                if let Some(mut renderer) = state.renderer.take() {
                    if force_full || !pending.is_empty() {
                        state.last_upload =
                            renderer.upload(gl, &state.shadow, &pending, force_full, linear);
                    }
                    renderer.draw(gl, src_w, src_h, uv_min, uv_max, scissor);
                    state.renderer = Some(renderer);
                }
            })),
        };
        ui.painter().add(cb);

        let painter = ui.painter_at(clip_rect);
        self.draw_overlays_for_src_rect(&painter, dst_rect, src_rect, show_rects, show_heat);
        draw_tag(&painter, clip_rect, "Encoded (YCoCg)");
    }

    fn draw_split_wipe(&mut self, ui: &mut egui::Ui, viewport: egui::Rect) {
        let src_rect = self.compute_src_rect(viewport, self.zoom);
        let dst_rect = self.fit_dst_rect_in_viewport(viewport, src_rect);
        let t = self.wipe_pos.clamp(0.0, 1.0);

        let (first_clip, second_clip, split_pts, handle_center) = match self.split_orientation {
            SplitOrientation::Horizontal => {
                let split_x = dst_rect.min.x + dst_rect.width() * t;
                let c1 =
                    egui::Rect::from_min_max(dst_rect.min, egui::pos2(split_x, dst_rect.max.y));
                let c2 =
                    egui::Rect::from_min_max(egui::pos2(split_x, dst_rect.min.y), dst_rect.max);
                (
                    c1,
                    c2,
                    [
                        egui::pos2(split_x, dst_rect.min.y),
                        egui::pos2(split_x, dst_rect.max.y),
                    ],
                    egui::pos2(split_x, dst_rect.center().y),
                )
            }
            SplitOrientation::Vertical => {
                let split_y = dst_rect.min.y + dst_rect.height() * t;
                let c1 =
                    egui::Rect::from_min_max(dst_rect.min, egui::pos2(dst_rect.max.x, split_y));
                let c2 =
                    egui::Rect::from_min_max(egui::pos2(dst_rect.min.x, split_y), dst_rect.max);
                (
                    c1,
                    c2,
                    [
                        egui::pos2(dst_rect.min.x, split_y),
                        egui::pos2(dst_rect.max.x, split_y),
                    ],
                    egui::pos2(dst_rect.center().x, split_y),
                )
            }
        };

        if first_clip.width() > 1.0 && first_clip.height() > 1.0 {
            self.draw_original_clipped(ui, dst_rect, first_clip, src_rect, "Original");
        }
        if second_clip.width() > 1.0 && second_clip.height() > 1.0 {
            self.draw_decoded_clipped(
                ui,
                dst_rect,
                second_clip,
                src_rect,
                true,
                self.show_dirty_rects,
                self.show_mode_heatmap,
            );
        }

        let handle_size = match self.split_orientation {
            SplitOrientation::Horizontal => egui::vec2(18.0, dst_rect.height()),
            SplitOrientation::Vertical => egui::vec2(dst_rect.width(), 18.0),
        };
        let handle_rect = egui::Rect::from_center_size(handle_center, handle_size);
        let resp = ui.interact(
            handle_rect,
            ui.id().with("wipe_handle"),
            egui::Sense::drag(),
        );
        if resp.drag_started() {
            self.dragging_wipe = true;
        }
        if resp.dragged() {
            if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                self.wipe_pos = match self.split_orientation {
                    SplitOrientation::Horizontal => {
                        ((pos.x - dst_rect.min.x) / dst_rect.width().max(1.0)).clamp(0.0, 1.0)
                    }
                    SplitOrientation::Vertical => {
                        ((pos.y - dst_rect.min.y) / dst_rect.height().max(1.0)).clamp(0.0, 1.0)
                    }
                };
            }
        }
        if resp.drag_stopped() {
            self.dragging_wipe = false;
        }

        let painter = ui.painter_at(dst_rect);
        painter.line_segment(split_pts, egui::Stroke::new(2.0, egui::Color32::WHITE));
        painter.circle_filled(handle_center, 10.0, egui::Color32::WHITE);
    }

    fn draw_overlays_for_src_rect(
        &self,
        painter: &egui::Painter,
        dst_rect: egui::Rect,
        src_rect: egui::Rect,
        show_rects: bool,
        show_heat: bool,
    ) {
        let sx = dst_rect.width() / src_rect.width().max(1.0);
        let sy = dst_rect.height() / src_rect.height().max(1.0);
        let map_rect = |x0: f32, y0: f32, x1: f32, y1: f32| -> Option<egui::Rect> {
            let ix0 = x0.max(src_rect.min.x);
            let iy0 = y0.max(src_rect.min.y);
            let ix1 = x1.min(src_rect.max.x);
            let iy1 = y1.min(src_rect.max.y);
            if ix1 <= ix0 || iy1 <= iy0 {
                return None;
            }
            Some(egui::Rect::from_min_max(
                egui::pos2(
                    dst_rect.min.x + (ix0 - src_rect.min.x) * sx,
                    dst_rect.min.y + (iy0 - src_rect.min.y) * sy,
                ),
                egui::pos2(
                    dst_rect.min.x + (ix1 - src_rect.min.x) * sx,
                    dst_rect.min.y + (iy1 - src_rect.min.y) * sy,
                ),
            ))
        };

        if show_heat {
            let total = self.pipeline.grid.total_tiles.as_u16();
            for i in 0..total {
                let idx = TileIndex(i);
                let Some(coord) = self.pipeline.grid.index_to_coord(idx) else {
                    continue;
                };
                let x0 = coord.x.as_u8() as f32 * TILE_W as f32;
                let y0 = coord.y.as_u8() as f32 * TILE_H as f32;
                let Some(r) = map_rect(x0, y0, x0 + TILE_W as f32, y0 + TILE_H as f32) else {
                    continue;
                };
                let color = match self.pipeline.tile_modes[idx.as_usize()] {
                    TileMode::Sub444 => egui::Color32::from_rgba_unmultiplied(60, 210, 90, 48),
                    TileMode::Sub420 => egui::Color32::from_rgba_unmultiplied(60, 150, 240, 72),
                    TileMode::Packed420 => egui::Color32::from_rgba_unmultiplied(245, 165, 40, 105),
                    TileMode::Raw420 => egui::Color32::from_rgba_unmultiplied(240, 55, 55, 115),
                };
                painter.rect_filled(r, 0.0, color);
            }
        }

        if show_rects {
            let stroke = egui::Stroke::new(2.0, egui::Color32::from_rgb(255, 70, 70));
            for r in &self.pipeline.metrics.dirty_rects {
                let x0 = r.x.as_u16() as f32;
                let y0 = r.y.as_u16() as f32;
                let x1 = x0 + r.width.as_u16() as f32;
                let y1 = y0 + r.height.as_u16() as f32;
                if let Some(mapped) = map_rect(x0, y0, x1, y1) {
                    painter.rect_stroke(mapped, 0.0, stroke, egui::StrokeKind::Inside);
                }
            }
        }
    }

    fn draw_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();

        egui::Panel::left("controls")
            .resizable(true)
            .default_size(300.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.heading("VoxyTile GPU Viewer");
                    ui.label("3 x R8 (Y/Co/Cg) -> GLSL RGB");
                    ui.separator();

                    // Группировка изображений по высоте кадра (1080p, 2K и т.д.)
                    ui.strong("Frames (by height)");
                    let mut groups: BTreeMap<u16, Vec<(usize, &LoadedImage)>> = BTreeMap::new();
                    for (idx, img) in self.images.iter().enumerate() {
                        groups.entry(img.height).or_default().push((idx, img));
                    }

                    let mut next_idx = None;
                    for (height, entries) in groups {
                        let header_label =
                            format!("{} [{}]", height_group_label(height), entries.len());
                        egui::CollapsingHeader::new(header_label)
                            .id_salt(("frame_group", height))
                            .default_open(true)
                            .show(ui, |ui| {
                                for (idx, img) in entries {
                                    let label =
                                        format!("{} ({}x{})", img.name, img.width, img.height);
                                    if ui
                                        .selectable_label(idx == self.selected_idx, label)
                                        .clicked()
                                    {
                                        next_idx = Some(idx);
                                    }
                                }
                            });
                    }
                    if let Some(idx) = next_idx {
                        self.select_image(idx);
                    }

                    ui.separator();

                    ui.strong("Codec & Profile");
                    let mut reencode = false;
                    egui::ComboBox::from_label("Profile")
                        .selected_text(format!("{:?}", self.profile))
                        .show_ui(ui, |ui| {
                            reencode |= ui
                                .selectable_value(
                                    &mut self.profile,
                                    PowerProfile::Desktop,
                                    "Desktop",
                                )
                                .changed();
                            reencode |= ui
                                .selectable_value(
                                    &mut self.profile,
                                    PowerProfile::MobileBalanced,
                                    "MobileBalanced",
                                )
                                .changed();
                            reencode |= ui
                                .selectable_value(
                                    &mut self.profile,
                                    PowerProfile::MobileEco,
                                    "MobileEco",
                                )
                                .changed();
                        });

                    reencode |= ui
                        .checkbox(&mut self.hw_available, "HW codec available (Early Abort)")
                        .changed();
                    reencode |= ui
                        .checkbox(&mut self.force_420, "Force 4:2:0 (compare text sharpness)")
                        .changed();
                    ui.checkbox(&mut self.enable_rir, "Enable finite RIR (Idle Silence)");

                    ui.horizontal(|ui| {
                        if ui.button("Force Keyframe").clicked() {
                            reencode = true;
                        }
                        if ui.button("Step +1").clicked() {
                            self.pipeline.sim_tick = self.pipeline.sim_tick.wrapping_add(1);
                            self.encode_and_decode_frame(false);
                        }
                    });

                    if reencode {
                        self.encode_and_decode_frame(true);
                    }

                    ui.separator();

                    ui.strong("Live Delta Simulator");
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut self.sim_mode, SimMode::Paused, "Paused");
                        ui.selectable_value(
                            &mut self.sim_mode,
                            SimMode::CursorTyping,
                            "Cursor+Text",
                        );
                        ui.selectable_value(&mut self.sim_mode, SimMode::MovingBox, "Moving Box");
                        ui.selectable_value(&mut self.sim_mode, SimMode::StaticRir, "Static RIR");
                    });
                    ui.add(egui::Slider::new(&mut self.sim_fps, 5..=60).text("Sim FPS"));

                    ui.separator();

                    ui.strong("Compare & Camera");
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut self.compare_mode, CompareMode::Single, "Single");
                        ui.selectable_value(
                            &mut self.compare_mode,
                            CompareMode::SideBySide,
                            "Side-by-Side",
                        );
                        ui.selectable_value(
                            &mut self.compare_mode,
                            CompareMode::SplitWipe,
                            "Split Wipe",
                        );
                    });
                    if self.compare_mode != CompareMode::Single {
                        ui.horizontal_wrapped(|ui| {
                            ui.selectable_value(
                                &mut self.split_orientation,
                                SplitOrientation::Horizontal,
                                "Horizontal",
                            );
                            ui.selectable_value(
                                &mut self.split_orientation,
                                SplitOrientation::Vertical,
                                "Vertical",
                            );
                        });
                    }
                    if self.compare_mode == CompareMode::SplitWipe {
                        ui.add(egui::Slider::new(&mut self.wipe_pos, 0.0..=1.0).text("Wipe"));
                    }
                    ui.horizontal(|ui| {
                        ui.monospace(format!("Zoom: {:.1}x", self.zoom));
                        if ui.button("1:1").clicked() {
                            self.zoom = 1.0 / ctx.pixels_per_point().max(1.0);
                        }
                        if ui.button("Reset").clicked() {
                            self.reset_camera();
                        }
                    });
                    ui.small("Wheel: zoom | Middle/Shift+Drag: pan");

                    ui.separator();

                    ui.strong("View & Overlays");
                    if ui
                        .checkbox(&mut self.show_diff_x8, "Diff x8 (|orig - dec|)")
                        .changed()
                    {
                        self.compare_dirty = true;
                    }
                    ui.checkbox(&mut self.show_dirty_rects, "Show GPU dirty_rects");
                    ui.checkbox(&mut self.show_mode_heatmap, "Show TileMode heatmap");
                    if ui
                        .checkbox(&mut self.linear_filter, "GL_LINEAR (off = NEAREST)")
                        .changed()
                    {
                        self.shared_gpu.lock().unwrap().linear_filter = self.linear_filter;
                        self.compare_dirty = true;
                    }

                    if self.show_mode_heatmap {
                        ui.horizontal_wrapped(|ui| {
                            ui.colored_label(egui::Color32::from_rgb(70, 210, 100), "■ 4:4:4");
                            ui.colored_label(egui::Color32::from_rgb(70, 150, 240), "■ 4:2:0");
                            ui.colored_label(egui::Color32::from_rgb(245, 165, 45), "■ Packed420");
                            ui.colored_label(egui::Color32::from_rgb(235, 65, 65), "■ Raw420");
                        });
                    }

                    ui.separator();

                    let m = &self.pipeline.metrics;
                    let upload = self.shared_gpu.lock().unwrap().last_upload;
                    let total_tiles = self.pipeline.grid.total_tiles.as_usize();

                    ui.strong("Telemetry");
                    ui.monospace(format!(
                        "Frame #{} ({}) | {}x{}",
                        m.frame_number,
                        if m.is_keyframe { "KEY" } else { "DELTA" },
                        self.pipeline.width,
                        self.pipeline.height
                    ));
                    let codec_line = if let Some(reason) = m.early_abort {
                        format!("Codec: ABORT -> H264Hw ({reason:?})")
                    } else if m.hw_bypassed {
                        "Codec: H264Hw (VoxyTile bypassed)".to_string()
                    } else {
                        format!("Codec: {:?}", m.active_codec)
                    };
                    ui.monospace(codec_line);
                    ui.monospace(format!(
                        "Dirty: {}/{} (diff={}, rir={}{})",
                        m.stats.dirty_tiles.as_u16(),
                        total_tiles,
                        m.diff_dirty,
                        m.rir_step,
                        if m.rir_idle { ", IDLE" } else { "" }
                    ));
                    ui.monospace(format!(
                        "4:4:4={} | 4:2:0={}",
                        m.stats.sub444_tiles.as_u16(),
                        m.stats.sub420_tiles.as_u16()
                    ));
                    ui.monospace(format!(
                        "P420={}  | Raw420={} | ent={:.1}%",
                        m.stats.packed420_tiles.as_u16(),
                        m.stats.raw420_tiles.as_u16(),
                        m.stats.incompressible_permille().as_u16() as f64 / 10.0
                    ));
                    ui.monospace(format!(
                        "Wire: {:.1} KB ({} dgrams)",
                        m.stats.wire_bytes as f64 / 1024.0,
                        m.stats.datagram_count
                    ));
                    ui.monospace(format!(
                        "CPU: diff {:.2} | enc {:.2} | dec {:.2} ms",
                        m.diff_time.as_secs_f64() * 1000.0,
                        m.enc_time.as_secs_f64() * 1000.0,
                        m.dec_time.as_secs_f64() * 1000.0
                    ));
                    ui.monospace(format!(
                        "GPU: upload {:.2} ms ({:.1} KB, {} rects{})",
                        upload.upload_time.as_secs_f64() * 1000.0,
                        upload.uploaded_bytes as f64 / 1024.0,
                        upload.uploaded_rects,
                        if upload.full_upload { " FULL" } else { "" }
                    ));
                });
            });

        self.sync_compare_textures(&ctx);

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(18, 18, 22))
                    .inner_margin(egui::Margin::ZERO),
            )
            .show(ui, |ui| {
                let avail = ui.available_size();
                if avail.x <= 4.0 || avail.y <= 4.0 {
                    return;
                }

                match self.compare_mode {
                    CompareMode::Single => {
                        let (pane_rect, _) = ui.allocate_exact_size(avail, egui::Sense::hover());
                        self.handle_camera_input(ui, pane_rect);
                        let src_rect = self.compute_src_rect(pane_rect, self.zoom);
                        let dst_rect = self.fit_dst_rect_in_viewport(pane_rect, src_rect);
                        self.draw_decoded_clipped(
                            ui,
                            dst_rect,
                            dst_rect,
                            src_rect,
                            false,
                            self.show_dirty_rects,
                            self.show_mode_heatmap,
                        );
                    }
                    CompareMode::SideBySide => {
                        let gap = 4.0;
                        let (left_vp, right_vp) = match self.split_orientation {
                            SplitOrientation::Horizontal => {
                                let half_w = ((avail.x - gap) * 0.5).max(1.0);
                                let l = egui::Rect::from_min_size(
                                    ui.min_rect().min,
                                    egui::vec2(half_w, avail.y),
                                );
                                let r = egui::Rect::from_min_size(
                                    egui::pos2(l.max.x + gap, l.min.y),
                                    egui::vec2(half_w, avail.y),
                                );
                                (l, r)
                            }
                            SplitOrientation::Vertical => {
                                let half_h = ((avail.y - gap) * 0.5).max(1.0);
                                let t = egui::Rect::from_min_size(
                                    ui.min_rect().min,
                                    egui::vec2(avail.x, half_h),
                                );
                                let b = egui::Rect::from_min_size(
                                    egui::pos2(t.min.x, t.max.y + gap),
                                    egui::vec2(avail.x, half_h),
                                );
                                (t, b)
                            }
                        };
                        let union_vp = left_vp.union(right_vp);
                        let _ = ui.allocate_exact_size(avail, egui::Sense::hover());
                        self.handle_camera_input(ui, union_vp);

                        let src_rect = self.compute_src_rect(union_vp, self.zoom);
                        let left_dst = self.fit_dst_rect_in_viewport(left_vp, src_rect);
                        let right_dst = self.fit_dst_rect_in_viewport(right_vp, src_rect);
                        self.draw_original_clipped(ui, left_dst, left_dst, src_rect, "Original");
                        self.draw_decoded_clipped(
                            ui,
                            right_dst,
                            right_dst,
                            src_rect,
                            false,
                            self.show_dirty_rects,
                            self.show_mode_heatmap,
                        );
                    }
                    CompareMode::SplitWipe => {
                        let (pane_rect, _) = ui.allocate_exact_size(avail, egui::Sense::hover());
                        self.handle_camera_input(ui, pane_rect);
                        self.draw_split_wipe(ui, pane_rect);
                    }
                }
            });
    }
}

fn draw_tag(painter: &egui::Painter, rect: egui::Rect, text: &str) {
    let badge = egui::Rect::from_min_size(rect.min + egui::vec2(8.0, 8.0), egui::vec2(130.0, 22.0));
    painter.rect_filled(
        badge,
        4.0,
        egui::Color32::from_rgba_unmultiplied(15, 15, 20, 190),
    );
    painter.text(
        badge.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::monospace(12.0),
        egui::Color32::WHITE,
    );
}

impl eframe::App for ViewerApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick_logic(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw_ui(ui);
    }

    fn on_exit(&mut self, gl: Option<&glow::Context>) {
        if let Some(gl) = gl {
            if let Some(renderer) = self.shared_gpu.lock().unwrap().renderer.take() {
                renderer.destroy(gl);
            }
        }
    }
}

fn flush_batch(
    batch: &mut TileBatchWriter<'_>,
    stats: &mut FrameEncodeStats,
    shadow: &mut TileShadowBuffer,
    dec_scratch: &mut TileScratch,
    dec_time: &mut Duration,
) {
    if batch.is_empty() {
        return;
    }

    stats.datagram_count = stats.datagram_count.saturating_add(1);
    stats.wire_bytes = stats
        .wire_bytes
        .saturating_add((DATAGRAM_HEADER_BYTES + batch.len()) as u32);

    let t_dec = Instant::now();
    for item in TileBatchIter::new(batch.as_slice()) {
        let (sub, data) = item.expect("valid batch");
        VoxyTileDecoder::decode_tile(sub, data, shadow, dec_scratch).unwrap();
    }
    *dec_time += t_dec.elapsed();
    batch.clear();
}

fn apply_sim_overlay(bgra: &mut [u8], w: usize, h: usize, mode: SimMode, tick: u64) {
    match mode {
        SimMode::Paused | SimMode::StaticRir => {}
        SimMode::CursorTyping => {
            let line_y = (h / 2).saturating_sub(20);
            let typed_chars = (tick % 60) as usize;
            let base_x = (w / 4).min(w.saturating_sub(640));

            for c in 0..typed_chars {
                let cx = base_x + c * 9;
                fill_rect(bgra, w, h, cx, line_y, 6, 12, [220, 235, 245, 255]);
            }
            if (tick / 15).is_multiple_of(2) {
                let cursor_x = base_x + typed_chars * 9 + 2;
                fill_rect(
                    bgra,
                    w,
                    h,
                    cursor_x,
                    line_y.saturating_sub(2),
                    2,
                    16,
                    [110, 220, 255, 255],
                );
            }
        }
        SimMode::MovingBox => {
            let bw = 220usize.min(w / 3);
            let bh = 130usize.min(h / 3);
            let span_x = w.saturating_sub(bw).max(1);
            let span_y = h.saturating_sub(bh).max(1);
            let px = (tick as usize * 11) % (span_x * 2);
            let py = (tick as usize * 7) % (span_y * 2);
            let bx = px.min(span_x * 2 - px);
            let by = py.min(span_y * 2 - py);
            fill_rect(bgra, w, h, bx, by, bw, bh, [52, 46, 40, 255]);
            fill_rect(bgra, w, h, bx, by, bw, 22, [190, 120, 75, 255]);
            fill_rect(
                bgra,
                w,
                h,
                bx + 16,
                by + 40,
                bw.saturating_sub(32),
                10,
                [220, 220, 225, 255],
            );
            fill_rect(
                bgra,
                w,
                h,
                bx + 16,
                by + 62,
                bw.saturating_sub(64),
                10,
                [195, 215, 195, 255],
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_rect(
    bgra: &mut [u8],
    w: usize,
    h: usize,
    x0: usize,
    y0: usize,
    rw: usize,
    rh: usize,
    color: [u8; 4],
) {
    let x1 = (x0 + rw).min(w);
    let y1 = (y0 + rh).min(h);
    for y in y0..y1 {
        let row = y * w * 4;
        for x in x0..x1 {
            let off = row + x * 4;
            bgra[off..off + 4].copy_from_slice(&color);
        }
    }
}

fn load_image_bgra(path: &Path) -> LoadedImage {
    let img = image::open(path).expect("open image").to_rgba8();
    let (w, h) = img.dimensions();
    let mut bgra = Vec::with_capacity((w * h * 4) as usize);
    for px in img.pixels() {
        bgra.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }
    LoadedImage {
        name: path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("image")
            .to_string(),
        width: u16::try_from(w).expect("width fits u16"),
        height: u16::try_from(h).expect("height fits u16"),
        bgra,
    }
}

fn make_synthetic_ui() -> LoadedImage {
    let (w, h) = (1920usize, 1080usize);
    let mut bgra = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let off = (y * w + x) * 4;
            let is_text = (y % 18) < 10 && (x % 9) < 5 && x > 240 && x < 1600;
            let (b, g, r) = if x < 220 {
                (38, 34, 32)
            } else if is_text {
                (210, 215, 220)
            } else {
                (45, 43, 40)
            };
            bgra[off..off + 4].copy_from_slice(&[b, g, r, 255]);
        }
    }
    LoadedImage {
        name: "synthetic_ui_1080p".to_string(),
        width: w as u16,
        height: h as u16,
        bgra,
    }
}

fn collect_initial_images() -> Vec<LoadedImage> {
    let cli_paths: Vec<PathBuf> = env::args().skip(1).map(PathBuf::from).collect();
    if !cli_paths.is_empty() {
        return cli_paths.iter().map(|p| load_image_bgra(p)).collect();
    }

    let mut found = Vec::new();
    let screens_dir = Path::new("screens");
    if let Ok(entries) = fs::read_dir(screens_dir) {
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension().and_then(|s| s.to_str()).is_some_and(|ext| {
                        matches!(
                            ext.to_ascii_lowercase().as_str(),
                            "png" | "jpg" | "jpeg" | "bmp" | "webp"
                        )
                    })
            })
            .collect();
        paths.sort();
        for p in paths {
            found.push(load_image_bgra(&p));
        }
    }

    if found.is_empty() {
        found.push(make_synthetic_ui());
    }
    found
}

fn main() -> eframe::Result<()> {
    let images = collect_initial_images();
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1480.0, 920.0])
            .with_title("VoxyTile GPU Viewer (PoC 2 — Glow 3xR8 YCoCg)"),
        glow_options: eframe::egui_glow::GlowConfiguration {
            vsync: true,
            hardware_acceleration: eframe::egui_glow::HardwareAcceleration::Preferred,
            shader_version: None,
        },
        persist_window: false,
        ..Default::default()
    };

    eframe::run_native(
        "VoxyTile GPU Viewer",
        options,
        Box::new(move |cc| Ok(Box::new(ViewerApp::new(cc, images)))),
    )
}
