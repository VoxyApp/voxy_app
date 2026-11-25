//! Screen-pipeline. Принимает общую `Session` (одна на всё приложение).

use crate::Result;
use lib_media::clock::MediaClock;
#[cfg(not(target_arch = "wasm32"))]
#[cfg(target_os = "windows")]
use lib_media::vibravidio;
use lib_media::vibravidio::core::{
    CaptureSource, CaptureSourceKind, OwnedFrame, PixelFormat, ScreenBackend, ScreenBackendAsync,
    VideoConfig,
};
use lib_media::vibravidio::devices::Screen as VibraScreen;
use lib_media::vibravidio::platform::DefaultScreenBackend;
use lib_media::vibravidio::ringbuffer as video_rb;
use lib_media::vibravidio::thread::Priority;
use lib_media::video::kind::{VideoBus, VideoBusHandler, VideoStream};
use lib_media::video::logger::{VideoLogger, VideoLoggerHandle};
use lib_media::video::source::{VideoSource, VideoSourceHandle};
use lib_protocol::{Identity, Slot, Ssrc};
use lib_transport::{DatagramTransport, StreamTransport};
use lib_utils::time::Duration;

use tracing::info;

const SCREEN_RING: usize = 4;
const SCREEN_FPS: u32 = 30;

pub struct ScreenRig {
    _video_bus: VideoBusHandler,
    _screen: VibraScreen,
    _screen_source: VideoSourceHandle,
    _video_logger: VideoLoggerHandle,
}

pub async fn run_screen<T: DatagramTransport + StreamTransport + Clone>(
    transport: T,
) -> Result<(ScreenRig, VideoStream)> {
    let video_timer = MediaClock::new(
        Duration::from_millis(1000 / SCREEN_FPS as u64),
        lib_media::thread::Priority::Critical,
    );

    let (screen_writer, screen_reader) = video_rb::create_pair::<SCREEN_RING, OwnedFrame>();

    // X11 backend игнорирует width/height (берёт из attrs root окна), но fps
    // использует для rate-limit'а внутри capture_frame. Формат advisory
    // (BGRA на 24/32bpp) — реальный формат backend выставит сам.
    let screen_config = VideoConfig::new(1920, 1080, SCREEN_FPS, PixelFormat::Bgra8);
    let mut screen = VibraScreen::new(screen_config)?;

    let source = CaptureSource {
        id: "x11:root".into(),
        name: "probe".into(),
        kind: CaptureSourceKind::Monitor,
        thumbnail: None,
    };

    let backend = DefaultScreenBackend::open_source_async(&source).await?;

    #[cfg(not(target_arch = "wasm32"))]
    screen.run_with(
        backend,
        screen_writer,
        // screen не realtime: AboveNormal достаточно, Critical — для audio/camera.
        Priority::AboveNormal,
        #[cfg(target_os = "windows")]
        vibravidio::thread::MmcssValue::Video,
    )?;
    #[cfg(target_arch = "wasm32")]
    unimplemented!("screen capture not supported on wasm32");

    info!("✅ Screen opened");

    let video_bus: VideoBusHandler = VideoBus::spawn();

    let screen_identity = Identity(Ssrc(1003), Slot(0));
    let screen_publisher = video_bus.add_publisher(screen_identity)?;

    let screen_source = VideoSource::<SCREEN_RING>::new(
        screen_identity,
        video_timer.create_waiter(),
        screen_reader,
        screen_publisher,
    )
    .spawn();

    let video_logger_id = Identity(Ssrc(9004), Slot(0));
    let video_logger = VideoLogger::new(
        video_logger_id,
        "screen",
        video_bus.add_subscriber(screen_identity, video_logger_id)?,
    )
    .spawn();

    let ui_identity = Identity(Ssrc(9005), Slot(0));
    let ui_stream: VideoStream = video_bus.add_subscriber(screen_identity, ui_identity)?;

    Ok((
        ScreenRig {
            _video_bus: video_bus,
            _screen: screen,
            _screen_source: screen_source,
            _video_logger: video_logger,
        },
        ui_stream,
    ))
}
