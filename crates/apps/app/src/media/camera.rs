//! Видео-pipeline. Принимает общую `Session` (на будущее — для video stream
//! по сети), сейчас использует только локальную камеру.

use crate::Result;
use lib_media::clock::MediaClock;
#[cfg(not(target_arch = "wasm32"))]
#[cfg(target_os = "windows")]
use lib_media::vibravidio;
use lib_media::vibravidio::core::{OwnedFrame, PixelFormat, VideoConfig};
use lib_media::vibravidio::devices::Camera as VibraCamera;
use lib_media::vibravidio::ringbuffer as video_rb;
use lib_media::vibravidio::thread::Priority;
use lib_media::video::kind::{VideoBus, VideoBusHandler, VideoStream};
use lib_media::video::logger::{VideoLogger, VideoLoggerHandle};
use lib_media::video::source::{VideoSource, VideoSourceHandle};
use lib_protocol::{Identity, Slot, Ssrc};
use lib_transport::{DatagramTransport, StreamTransport};
use lib_utils::time::Duration;
use tracing::info;

const CAMERA_RING: usize = 4;
const CAMERA_FPS: u32 = 60;

pub struct CameraRig {
    _video_bus: VideoBusHandler,
    _camera: VibraCamera,
    _camera_source: VideoSourceHandle,
    _video_logger: VideoLoggerHandle,
}

pub async fn run_camera<T: StreamTransport + DatagramTransport + Clone>(
    transport: T,
) -> Result<(CameraRig, VideoStream)> {
    let video_timer = MediaClock::new(
        Duration::from_millis(1000 / CAMERA_FPS as u64),
        lib_media::thread::Priority::Critical,
    );

    let (camera_writer, camera_reader) = video_rb::create_pair::<CAMERA_RING, OwnedFrame>();

    let camera_config = VideoConfig::new(640, 480, CAMERA_FPS, PixelFormat::Yuyv);
    let mut camera = VibraCamera::new(camera_config)?;

    #[cfg(not(target_arch = "wasm32"))]
    camera.run(
        camera_writer,
        Priority::Critical,
        #[cfg(target_os = "windows")]
        vibravidio::thread::MmcssValue::Video,
    )?;
    #[cfg(target_arch = "wasm32")]
    return Err(Error::AsyncRequired);

    info!("✅ Camera opened");

    let video_bus: VideoBusHandler = VideoBus::spawn();

    let camera_identity = Identity(Ssrc(1002), Slot(0));
    let camera_publisher = video_bus.add_publisher(camera_identity)?;

    let camera_source = VideoSource::<CAMERA_RING>::new(
        camera_identity,
        video_timer.create_waiter(),
        camera_reader,
        camera_publisher,
    )
    .spawn();

    let video_logger_id = Identity(Ssrc(9002), Slot(0));
    let video_logger = VideoLogger::new(
        video_logger_id,
        "camera",
        video_bus.add_subscriber(camera_identity, video_logger_id)?,
    )
    .spawn();

    let ui_identity = Identity(Ssrc(9003), Slot(0));
    let ui_stream: VideoStream = video_bus.add_subscriber(camera_identity, ui_identity)?;

    Ok((
        CameraRig {
            _video_bus: video_bus,
            _camera: camera,
            _camera_source: camera_source,
            _video_logger: video_logger,
        },
        ui_stream,
    ))
}
