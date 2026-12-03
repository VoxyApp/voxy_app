use egui::{ColorImage, TextureHandle, TextureOptions};
use lib_media::video::VideoFrame;

/// Буфер для YUYV/NV12 → RGBA8 конверсии + `egui::TextureHandle`.
///
/// Жизненный цикл:
///   1. `new()` — ничего не грузит.
///   2. `update(ctx, &frame)` — конвертирует в RGBA8, грузит/обновляет текстуру.
///   3. `show(ui)` — рисует текстуру в текущий `Ui`.
///
/// `update` возвращает `true`, если текстура реально обновилась
/// (пригодится для `ctx.request_repaint()`).
pub struct VideoTexture {
    handle: Option<TextureHandle>,
    /// Переиспользуемый RGBA8-буфер. Размер = `width * height * 4`.
    /// Растёт при смене разрешения, но никогда не сжимается.
    scratch: Vec<u8>,
    /// Размер последнего успешного кадра — для пересоздания текстуры
    /// при смене разрешения (экран/окно могут менять размер на лету).
    last_size: (u32, u32),
}

impl VideoTexture {
    pub fn new() -> Self {
        Self {
            handle: None,
            scratch: Vec::new(),
            last_size: (0, 0),
        }
    }

    /// Конвертирует кадр в RGBA8 и грузит в текстуру.
    ///
    /// `true` — текстура обновилась; `false` — пустой кадр или
    /// неподдерживаемый формат (в этом случае текстура остаётся прежней).
    pub fn update(&mut self, ctx: &egui::Context, frame: &VideoFrame) -> bool {
        voxy_common::alloc_scope!("video::texture_update");
        let (w, h) = (frame.width as usize, frame.height as usize);

        if w == 0 || h == 0 {
            return false;
        }

        let needed = w * h * 4;

        if self.scratch.len() < needed {
            self.scratch.resize(needed, 0);
        }

        let n = frame.to_rgba8(&mut self.scratch);

        if n == 0 {
            tracing::warn!(
                "VideoTexture: to_rgba8 failed for {:?} {}x{}",
                frame.format,
                w,
                h,
            );
            return false;
        }

        let image = ColorImage::from_rgba_unmultiplied([w, h], &self.scratch[..n]);

        match &mut self.handle {
            Some(tex) if self.last_size == (w as u32, h as u32) => {
                tex.set(image, TextureOptions::LINEAR);
            }
            _ => {
                self.handle =
                    Some(ctx.load_texture("vibravidio-frame", image, TextureOptions::LINEAR));
                self.last_size = (w as u32, h as u32);
            }
        }

        true
    }

    /// Рисует текстуру в `ui`, вписывая в доступное место с сохранением
    /// пропорций. Если текстура ещё не загружена — ничего не рисует.
    pub fn show(&self, ui: &mut egui::Ui) {
        let Some(tex) = &self.handle else { return };
        let available = ui.available_size();
        let tex_size = tex.size_vec2();
        if tex_size.x <= 0.0 || tex_size.y <= 0.0 {
            return;
        }
        let scale = (available.x / tex_size.x)
            .min(available.y / tex_size.y)
            .min(1.0); // не растягиваем маленькие кадры
        ui.image((tex.id(), tex_size * scale));
    }

    pub fn texture_id(&self) -> Option<egui::TextureId> {
        self.handle.as_ref().map(|t| t.id())
    }

    pub fn size(&self) -> Option<(u32, u32)> {
        self.handle.as_ref().map(|_| self.last_size)
    }
}

impl Default for VideoTexture {
    fn default() -> Self {
        Self::new()
    }
}
