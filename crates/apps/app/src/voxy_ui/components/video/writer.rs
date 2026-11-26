//! Writer/Reader для видео-текстур.
//!
//! Writer: подписан на `VideoStream`, как `VideoLogger`. На каждый кадр
//! кладёт его в `watch`-канал и дёргает `ctx.request_repaint()`.
//! Тайминги диктует шина — writer блокируется на `recv()`, не спит.
//!
//! Reader: отдаёт UI самый свежий кадр, `None` если нового не было.

use egui::Context;
use lib_media::video::frame::VideoFrame;
use lib_media::video::kind::VideoStream;
use lib_utils::thread;
use tokio::sync::watch;

pub struct VideoWriterHandle {
    #[allow(unused)]
    handle: thread::JoinHandle<()>,
}

pub struct VideoWriter {
    ctx: Context,
    stream: VideoStream,
    sender: watch::Sender<Option<VideoFrame>>,
}

impl VideoWriter {
    /// Возвращает writer (для `spawn`) и reader (для UI).
    /// `watch` — атомарный канал «последнее значение», без Mutex.
    pub fn new(ctx: Context, stream: VideoStream) -> (Self, VideoReader) {
        let (sender, rx) = watch::channel::<Option<VideoFrame>>(None);
        let writer = Self {
            ctx,
            stream,
            sender,
        };
        let reader = VideoReader {
            rx,
            last_seq: u32::MAX,
        };
        (writer, reader)
    }

    pub fn spawn(self) -> VideoWriterHandle {
        let handle = thread::spawn(move || {
            // recv() блокирует до кадра. Просыпаемся ровно когда
            // CameraSource опубликовал в шину — не по таймеру.
            while let Ok(frame) = self.stream.recv() {
                self.sender.send_replace(Some(frame));
                // Единственная синхронизация с egui: разбудить UI на кадр.
                self.ctx.request_repaint();
            }
            tracing::debug!("🎬 VideoWriter stopped");
        });

        VideoWriterHandle { handle }
    }
}

pub struct VideoReader {
    rx: watch::Receiver<Option<VideoFrame>>,
    last_seq: u32,
}

impl VideoReader {
    /// `Some(frame)` — есть новый кадр с прошлого вызова.
    /// `None` — нового кадра нет (тот же seq или writer ещё не прислал).
    pub fn try_take(&mut self) -> Option<VideoFrame> {
        let guard = self.rx.borrow();
        let frame = guard.as_ref()?;
        if frame.seq == self.last_seq {
            return None;
        }
        self.last_seq = frame.seq;
        Some(frame.clone())
    }
}
