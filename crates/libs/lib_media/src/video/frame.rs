//! Видеокадр — аналог `AudioFrame` из `lib_media::audio`.
//!
//! Поля симметричны `AudioFrame`:
//!   samples         → pixels
//!   sample_rate     → (width, height, stride)
//!   channels        → format (format implies channels)
//!   typ             → format (+color)
//!   timestamp       → timestamp
//!   seq             → seq
//!   identity        → identity
//!
//! Конструирование — инлайн, как `AudioFrame { ... }` в `MicSource`.
//! `to_rgba8` — единственное место, где конверсии форматов YUV↔RGB.

use lib_protocol::{Identity, bytes::Bytes};
use vibravidio::core::{ColorSpace as CoreColor, PixelFormat as CorePixelFormat};

// ============================================================================
// VideoFormat
// ============================================================================

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VideoFormat {
    Rgba8,
    Bgra8,
    Rgb8,
    Bgr8,
    Nv12,
    I420,
    Yuyv,
}

impl VideoFormat {
    pub const fn from_core(p: CorePixelFormat) -> Self {
        use CorePixelFormat as P;
        match p {
            P::Rgba8 => VideoFormat::Rgba8,
            P::Bgra8 => VideoFormat::Bgra8,
            P::Rgb8 => VideoFormat::Rgb8,
            P::Bgr8 => VideoFormat::Bgr8,
            P::Nv12 => VideoFormat::Nv12,
            P::I420 => VideoFormat::I420,
            P::Yuyv => VideoFormat::Yuyv,
        }
    }

    pub const fn to_core(self) -> CorePixelFormat {
        use CorePixelFormat as P;
        match self {
            VideoFormat::Rgba8 => P::Rgba8,
            VideoFormat::Bgra8 => P::Bgra8,
            VideoFormat::Rgb8 => P::Rgb8,
            VideoFormat::Bgr8 => P::Bgr8,
            VideoFormat::Nv12 => P::Nv12,
            VideoFormat::I420 => P::I420,
            VideoFormat::Yuyv => P::Yuyv,
        }
    }

    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            VideoFormat::Rgba8 | VideoFormat::Bgra8 => 4,
            VideoFormat::Rgb8 | VideoFormat::Bgr8 => 3,
            VideoFormat::Yuyv => 2,
            VideoFormat::Nv12 | VideoFormat::I420 => 0,
        }
    }

    /// Полный размер буфера одного кадра с учётом stride и planarity.
    /// `stride` — Y-plane bytesperline (для packed — row bytes).
    pub fn buffer_len(self, height: u32, stride: u32) -> usize {
        let h = height as usize;
        let s = stride as usize;
        match self {
            VideoFormat::Nv12 | VideoFormat::I420 => s * h * 3 / 2,
            _ => s * h,
        }
    }
}

// ============================================================================
// ColorSpace
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorSpace {
    Srgb,
    Bt601,
    Bt709,
}

impl ColorSpace {
    pub const fn from_core(c: CoreColor) -> Self {
        use CoreColor as C;
        match c {
            C::Srgb => ColorSpace::Srgb,
            C::Bt601 => ColorSpace::Bt601,
            C::Bt709 => ColorSpace::Bt709,
        }
    }

    pub const fn to_core(self) -> CoreColor {
        use CoreColor as C;
        match self {
            ColorSpace::Srgb => C::Srgb,
            ColorSpace::Bt601 => C::Bt601,
            ColorSpace::Bt709 => C::Bt709,
        }
    }
}

// ============================================================================
// VideoFrame
// ============================================================================

/// Владеющий видеокадр.
///
/// `pixels: Bytes` — zero-copy переход из `OwnedFrame` (move `Bytes`),
/// и `clone()` — refcount bump. Полезно для `drain_latest` и broadcast-шины:
/// каждый subscriber получает ссылку на те же пиксели, без копирования.
#[derive(Debug, Clone)]
pub struct VideoFrame {
    pub pixels: Bytes,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub format: VideoFormat,
    pub color: ColorSpace,
    pub timestamp: u64,
    pub seq: u32,
    pub identity: Identity,
}

impl VideoFrame {
    #[inline(always)]
    pub fn as_rgba8_slice(&self) -> Option<&[u8]> {
        matches!(self.format, VideoFormat::Rgba8).then(|| &self.pixels[..])
    }

    pub const fn pixel_count(&self) -> usize {
        (self.width as usize) * (self.height as usize)
    }

    pub fn buffer_len(&self) -> usize {
        self.format.buffer_len(self.height, self.stride)
    }

    /// Универсальная конверсия в RGBA8. Поддерживает все `VideoFormat`.
    ///
    /// Возвращает число записанных байт.
    /// `0` — `dst` мал, `width`/`height` равны 0, или (для `Nv12`/`I420`)
    /// `dst` не хватает на полный YUV→RGB проход.
    pub fn to_rgba8(&self, dst: &mut [u8]) -> usize {
        let w = self.width as usize;
        let h = self.height as usize;
        let stride = self.stride as usize;
        let needed = w * h * 4;
        if dst.len() < needed || w == 0 || h == 0 {
            return 0;
        }
        let src: &[u8] = &self.pixels[..];

        match self.format {
            VideoFormat::Rgba8 => {
                if stride == w * 4 {
                    dst[..needed].copy_from_slice(&src[..needed]);
                } else {
                    for y in 0..h {
                        let s = y * stride;
                        let d = y * w * 4;
                        dst[d..d + w * 4].copy_from_slice(&src[s..s + w * 4]);
                    }
                }
                needed
            }
            VideoFormat::Bgra8 => {
                for y in 0..h {
                    let srow = &src[y * stride..y * stride + w * 4];
                    let drow = &mut dst[y * w * 4..(y + 1) * w * 4];
                    for x in 0..w {
                        drow[x * 4] = srow[x * 4 + 2];
                        drow[x * 4 + 1] = srow[x * 4 + 1];
                        drow[x * 4 + 2] = srow[x * 4];
                        drow[x * 4 + 3] = 255;
                    }
                }
                needed
            }
            VideoFormat::Rgb8 => {
                for y in 0..h {
                    let srow = &src[y * stride..y * stride + w * 3];
                    let drow = &mut dst[y * w * 4..(y + 1) * w * 4];
                    for x in 0..w {
                        drow[x * 4] = srow[x * 3];
                        drow[x * 4 + 1] = srow[x * 3 + 1];
                        drow[x * 4 + 2] = srow[x * 3 + 2];
                        drow[x * 4 + 3] = 255;
                    }
                }
                needed
            }
            VideoFormat::Bgr8 => {
                // BGR -> RGBA: swap 0 и 2, альфа = 255.
                for y in 0..h {
                    let srow = &src[y * stride..y * stride + w * 3];
                    let drow = &mut dst[y * w * 4..(y + 1) * w * 4];
                    for x in 0..w {
                        drow[x * 4] = srow[x * 3 + 2]; // R
                        drow[x * 4 + 1] = srow[x * 3 + 1]; // G
                        drow[x * 4 + 2] = srow[x * 3]; // B
                        drow[x * 4 + 3] = 255;
                    }
                }
                needed
            }
            VideoFormat::Nv12 => {
                let coeffs = color_coeffs(self.color);
                let y_plane = &src[..stride * h];
                let uv_plane = &src[stride * h..];
                for y in 0..h {
                    for x in 0..w {
                        let yy = y_plane[y * stride + x] as f32;
                        let uv_off = (y / 2) * stride + (x / 2) * 2;
                        let u = uv_plane[uv_off] as f32 - 128.0;
                        let v = uv_plane[uv_off + 1] as f32 - 128.0;
                        let [r, g, b] = yuv_to_rgb(yy, u, v, coeffs);
                        let o = (y * w + x) * 4;
                        dst[o] = r;
                        dst[o + 1] = g;
                        dst[o + 2] = b;
                        dst[o + 3] = 255;
                    }
                }
                needed
            }
            VideoFormat::I420 => {
                let coeffs = color_coeffs(self.color);
                let y_size = stride * h;
                let u_size = (stride / 2) * (h / 2);
                let y_plane = &src[..y_size];
                let u_plane = &src[y_size..y_size + u_size];
                let v_plane = &src[y_size + u_size..];
                for y in 0..h {
                    for x in 0..w {
                        let yy = y_plane[y * stride + x] as f32;
                        let ci = (y / 2) * (stride / 2) + (x / 2);
                        let u = u_plane[ci] as f32 - 128.0;
                        let v = v_plane[ci] as f32 - 128.0;
                        let [r, g, b] = yuv_to_rgb(yy, u, v, coeffs);
                        let o = (y * w + x) * 4;
                        dst[o] = r;
                        dst[o + 1] = g;
                        dst[o + 2] = b;
                        dst[o + 3] = 255;
                    }
                }
                needed
            }
            VideoFormat::Yuyv => {
                let coeffs = color_coeffs(self.color);
                for y in 0..h {
                    let srow = &src[y * stride..y * stride + w * 2];
                    let drow = &mut dst[y * w * 4..(y + 1) * w * 4];
                    let mut x = 0;
                    while x + 1 < w {
                        let y0 = srow[x * 2] as f32;
                        let u = srow[x * 2 + 1] as f32 - 128.0;
                        let y1 = srow[x * 2 + 2] as f32;
                        let v = srow[x * 2 + 3] as f32 - 128.0;

                        let [r0, g0, b0] = yuv_to_rgb(y0, u, v, coeffs);
                        drow[x * 4] = r0;
                        drow[x * 4 + 1] = g0;
                        drow[x * 4 + 2] = b0;
                        drow[x * 4 + 3] = 255;

                        let [r1, g1, b1] = yuv_to_rgb(y1, u, v, coeffs);
                        drow[(x + 1) * 4] = r1;
                        drow[(x + 1) * 4 + 1] = g1;
                        drow[(x + 1) * 4 + 2] = b1;
                        drow[(x + 1) * 4 + 3] = 255;

                        x += 2;
                    }
                }
                needed
            }
        }
    }
}

// ============================================================================
// YUV helpers
// ============================================================================

#[derive(Clone, Copy)]
struct YuvCoeffs {
    kr: f32,
    kg: f32,
    kb: f32,
}

fn color_coeffs(c: ColorSpace) -> YuvCoeffs {
    match c {
        ColorSpace::Bt709 => YuvCoeffs {
            kr: 0.2126,
            kg: 0.7152,
            kb: 0.0722,
        },
        _ => YuvCoeffs {
            kr: 0.299,
            kg: 0.587,
            kb: 0.114,
        },
    }
}

#[inline]
fn yuv_to_rgb(y: f32, u: f32, v: f32, c: YuvCoeffs) -> [u8; 3] {
    let y = 1.164 * (y - 16.0);
    let r = y + 2.0 * (1.0 - c.kr) * v;
    let g = y - (2.0 * c.kb * (1.0 - c.kb) / c.kg) * u - (2.0 * c.kr * (1.0 - c.kr) / c.kg) * v;
    let b = y + 2.0 * (1.0 - c.kb) * u;
    [
        r.clamp(0.0, 255.0) as u8,
        g.clamp(0.0, 255.0) as u8,
        b.clamp(0.0, 255.0) as u8,
    ]
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use lib_protocol::{Slot, Ssrc};
    use lib_utils::test::target_test;

    use super::*;

    fn ident() -> Identity {
        Identity(Ssrc(0), Slot(0))
    }

    fn rgba_frame(data: Vec<u8>, w: u32, h: u32, stride: u32) -> VideoFrame {
        VideoFrame {
            pixels: Bytes::from(data),
            width: w,
            height: h,
            stride,
            format: VideoFormat::Rgba8,
            color: ColorSpace::Srgb,
            timestamp: 0,
            seq: 0,
            identity: ident(),
        }
    }

    // ---- VideoFormat / ColorSpace -------------------------------------

    #[target_test]
    fn format_roundtrip_core() {
        for vf in [
            VideoFormat::Rgba8,
            VideoFormat::Bgra8,
            VideoFormat::Rgb8,
            VideoFormat::Nv12,
            VideoFormat::I420,
            VideoFormat::Yuyv,
        ] {
            assert_eq!(VideoFormat::from_core(vf.to_core()), vf);
        }
    }

    #[target_test]
    fn color_space_roundtrip_core() {
        for cs in [ColorSpace::Srgb, ColorSpace::Bt601, ColorSpace::Bt709] {
            assert_eq!(ColorSpace::from_core(cs.to_core()), cs);
        }
    }

    #[target_test]
    fn bytes_per_pixel_packed() {
        assert_eq!(VideoFormat::Rgba8.bytes_per_pixel(), 4);
        assert_eq!(VideoFormat::Bgra8.bytes_per_pixel(), 4);
        assert_eq!(VideoFormat::Rgb8.bytes_per_pixel(), 3);
        assert_eq!(VideoFormat::Yuyv.bytes_per_pixel(), 2);
    }

    #[target_test]
    fn bytes_per_pixel_planar() {
        assert_eq!(VideoFormat::Nv12.bytes_per_pixel(), 0);
        assert_eq!(VideoFormat::I420.bytes_per_pixel(), 0);
    }

    #[target_test]
    fn buffer_len_packed_1080p() {
        assert_eq!(
            VideoFormat::Rgba8.buffer_len(1080, 1920 * 4),
            1920 * 4 * 1080
        );
        assert_eq!(
            VideoFormat::Bgra8.buffer_len(1080, 1920 * 4),
            1920 * 4 * 1080
        );
        assert_eq!(
            VideoFormat::Rgb8.buffer_len(1080, 1920 * 3),
            1920 * 3 * 1080
        );
        assert_eq!(
            VideoFormat::Yuyv.buffer_len(1080, 1920 * 2),
            1920 * 2 * 1080
        );
    }

    #[target_test]
    fn buffer_len_planar_1080p() {
        let expected = 1920 * 1080 * 3 / 2;
        assert_eq!(VideoFormat::Nv12.buffer_len(1080, 1920), expected);
        assert_eq!(VideoFormat::I420.buffer_len(1080, 1920), expected);
    }

    #[target_test]
    fn buffer_len_with_stride_padding() {
        // V4L2 YUYV: bytesperline = 3872 (выравнивание), width*2 = 3844.
        assert_eq!(VideoFormat::Yuyv.buffer_len(1080, 3872), 3872 * 1080);
    }

    #[target_test]
    fn buffer_len_zero_dimensions() {
        assert_eq!(VideoFormat::Rgba8.buffer_len(0, 100), 0);
        assert_eq!(VideoFormat::Rgba8.buffer_len(100, 0), 0);
    }

    // ---- VideoFrame accessors -----------------------------------------

    #[target_test]
    fn pixel_count_and_buffer_len() {
        let f = rgba_frame(vec![0u8; 64], 4, 4, 16);
        assert_eq!(f.pixel_count(), 16);
        assert_eq!(f.buffer_len(), 64);
    }

    #[target_test]
    fn as_rgba8_slice_only_for_rgba() {
        let rgba = rgba_frame(vec![0u8; 8], 2, 1, 8);
        assert!(rgba.as_rgba8_slice().is_some());

        let bgra = VideoFrame {
            format: VideoFormat::Bgra8,
            ..rgba
        };
        assert!(bgra.as_rgba8_slice().is_none());
    }

    #[target_test]
    fn clone_shares_bytes_zero_copy() {
        let f = rgba_frame(vec![0u8; 1024], 16, 16, 64);
        let c = f.clone();
        assert_eq!(f.pixels.as_ptr(), c.pixels.as_ptr());
    }

    // ---- to_rgba8 -----------------------------------------------------

    #[target_test]
    fn to_rgba8_rgba_direct_copy() {
        let data = vec![1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
        let f = rgba_frame(data.clone(), 2, 2, 8);
        let mut out = [0u8; 16];
        assert_eq!(f.to_rgba8(&mut out), 16);
        assert_eq!(&out, data.as_slice());
    }

    #[target_test]
    fn to_rgba8_rgba_stride_padding_ignored() {
        // width=2, stride=12 (2*4 + 4 pad per row)
        let data = vec![
            1u8, 2, 3, 4, 5, 6, 7, 8, 0, 0, 0, 0, 9, 10, 11, 12, 13, 14, 15, 16, 0, 0, 0, 0,
        ];
        let f = rgba_frame(data, 2, 2, 12);
        let mut out = [0u8; 16];
        assert_eq!(f.to_rgba8(&mut out), 16);
        assert_eq!(&out[..8], &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(&out[8..], &[9, 10, 11, 12, 13, 14, 15, 16]);
    }

    #[target_test]
    fn to_rgba8_bgra_swaps_r_b() {
        let f = VideoFrame {
            pixels: Bytes::from(vec![10u8, 20, 30, 40, 50, 60, 70, 80]),
            width: 2,
            height: 1,
            stride: 8,
            format: VideoFormat::Bgra8,
            color: ColorSpace::Srgb,
            timestamp: 0,
            seq: 0,
            identity: ident(),
        };
        let mut out = [0u8; 8];
        assert_eq!(f.to_rgba8(&mut out), 8);
        assert_eq!(&out[..4], &[30, 20, 10, 255]);
        assert_eq!(&out[4..8], &[70, 60, 50, 255]);
    }

    #[target_test]
    fn to_rgba8_rgb_adds_alpha() {
        let f = VideoFrame {
            pixels: Bytes::from(vec![255u8, 128, 64, 10, 20, 30]),
            width: 2,
            height: 1,
            stride: 6,
            format: VideoFormat::Rgb8,
            color: ColorSpace::Srgb,
            timestamp: 0,
            seq: 0,
            identity: ident(),
        };
        let mut out = vec![0u8; 8];
        assert_eq!(f.to_rgba8(&mut out), 8);
        assert_eq!(&out[..4], &[255, 128, 64, 255]);
        assert_eq!(&out[4..8], &[10, 20, 30, 255]);
    }

    #[target_test]
    fn to_rgba8_yuyv_gray() {
        // Y=128 U=128 V=128 → серый (R≈G≈B).
        let f = VideoFrame {
            pixels: Bytes::from(vec![128u8, 128, 128, 128]),
            width: 2,
            height: 1,
            stride: 4,
            format: VideoFormat::Yuyv,
            color: ColorSpace::Bt601,
            timestamp: 0,
            seq: 0,
            identity: ident(),
        };
        let mut out = vec![0u8; 8];
        assert_eq!(f.to_rgba8(&mut out), 8);
        for px in out.chunks(4) {
            let (r, g, b) = (px[0] as i32, px[1] as i32, px[2] as i32);
            assert!((r - g).abs() < 3);
            assert!((g - b).abs() < 3);
            assert_eq!(px[3], 255);
        }
    }

    #[target_test]
    fn to_rgba8_dst_too_small_returns_zero() {
        let f = rgba_frame(vec![0u8; 16], 2, 2, 8);
        let mut small = vec![0u8; 4];
        assert_eq!(f.to_rgba8(&mut small), 0);
    }

    #[target_test]
    fn to_rgba8_zero_dimensions_returns_zero() {
        let f = rgba_frame(Vec::new(), 0, 0, 0);
        let mut out = vec![0u8; 16];
        assert_eq!(f.to_rgba8(&mut out), 0);
    }
}
