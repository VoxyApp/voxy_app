//! Единый контроллер: одна QUIC-сессия, три независимых pipeline'а
//! (audio, camera, screen). Сессия создаётся при первом `Enable*`
//! и переиспользуется остальными.

#[cfg(not(target_arch = "wasm32"))]
use lib_media::video::kind::VideoStream;
use lib_transport::quic::QuicClient;
use lib_transport::quic::transport::QuicTransport;
use lib_utils::runtime::tokio;
use tokio::sync::mpsc;
use tracing::{error, info};

use super::audio::{AudioRig, run_audio};
#[cfg(not(target_arch = "wasm32"))]
use super::camera::{CameraRig, run_camera};
use super::connection::connect;
#[cfg(target_os = "linux")]
use super::screen::{ScreenRig, run_screen};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AudioStatus {
    Disconnected,
    Connecting,
    Connected,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg(not(target_arch = "wasm32"))]
pub enum VideoStatus {
    Disconnected,
    Connecting,
    Connected,
}

enum Cmd {
    EnableAudio,
    DisableAudio,
    #[cfg(not(target_arch = "wasm32"))]
    EnableCamera,
    #[cfg(not(target_arch = "wasm32"))]
    DisableCamera,
    #[cfg(target_os = "linux")]
    EnableScreen,
    #[cfg(target_os = "linux")]
    DisableScreen,
}

enum Update {
    AudioReady,
    AudioFailed(String),
    #[cfg(not(target_arch = "wasm32"))]
    CameraReady(VideoStream),
    #[cfg(not(target_arch = "wasm32"))]
    CameraFailed(String),
    #[cfg(target_os = "linux")]
    ScreenReady(VideoStream),
    #[cfg(target_os = "linux")]
    ScreenFailed(String),
}

pub struct MediaController {
    cmd_tx: mpsc::Sender<Cmd>,
    update_rx: mpsc::Receiver<Update>,

    audio_status: AudioStatus,
    #[cfg(not(target_arch = "wasm32"))]
    camera_status: VideoStatus,
    #[cfg(target_os = "linux")]
    screen_status: VideoStatus,

    /// Готовые стримы, накопленные `poll()`. Забираются через `take_*`.
    #[cfg(not(target_arch = "wasm32"))]
    camera_stream: Option<VideoStream>,
    #[cfg(target_os = "linux")]
    screen_stream: Option<VideoStream>,

    #[allow(unused)]
    worker_handle: tokio::task::JoinHandle<()>,
}

impl MediaController {
    pub fn spawn(address: String) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>(8);
        let (update_tx, update_rx) = mpsc::channel::<Update>(8);

        let worker_handle = tokio::spawn(worker(cmd_rx, update_tx, address));

        Self {
            cmd_tx,
            update_rx,
            worker_handle,
            audio_status: AudioStatus::Disconnected,
            #[cfg(not(target_arch = "wasm32"))]
            camera_status: VideoStatus::Disconnected,
            #[cfg(target_os = "linux")]
            screen_status: VideoStatus::Disconnected,
            #[cfg(not(target_arch = "wasm32"))]
            camera_stream: None,
            #[cfg(target_os = "linux")]
            screen_stream: None,
        }
    }

    // ---- Audio ---------------------------------------------------------

    pub fn audio_status(&self) -> AudioStatus {
        self.audio_status
    }

    pub fn audio_is_connected(&self) -> bool {
        matches!(self.audio_status, AudioStatus::Connected)
    }

    pub fn request_audio_connect(&mut self) {
        if matches!(self.audio_status, AudioStatus::Disconnected) {
            self.audio_status = AudioStatus::Connecting;
            let _ = self.cmd_tx.try_send(Cmd::EnableAudio);
        }
    }

    pub fn disconnect_audio(&mut self) {
        if !matches!(self.audio_status, AudioStatus::Disconnected) {
            self.audio_status = AudioStatus::Disconnected;
            let _ = self.cmd_tx.try_send(Cmd::DisableAudio);
        }
    }

    // ---- Camera --------------------------------------------------------

    #[cfg(not(target_arch = "wasm32"))]
    pub fn camera_status(&self) -> VideoStatus {
        self.camera_status
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn camera_is_connected(&self) -> bool {
        matches!(self.camera_status, VideoStatus::Connected)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn request_camera_connect(&mut self) {
        if matches!(self.camera_status, VideoStatus::Disconnected) {
            self.camera_status = VideoStatus::Connecting;
            let _ = self.cmd_tx.try_send(Cmd::EnableCamera);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn disconnect_camera(&mut self) {
        if !matches!(self.camera_status, VideoStatus::Disconnected) {
            self.camera_status = VideoStatus::Disconnected;
            let _ = self.cmd_tx.try_send(Cmd::DisableCamera);
        }
    }

    // ---- Screen --------------------------------------------------------

    #[cfg(target_os = "linux")]
    pub fn screen_status(&self) -> VideoStatus {
        self.screen_status
    }

    #[cfg(target_os = "linux")]
    pub fn screen_is_connected(&self) -> bool {
        matches!(self.screen_status, VideoStatus::Connected)
    }

    #[cfg(target_os = "linux")]
    pub fn request_screen_connect(&mut self) {
        if matches!(self.screen_status, VideoStatus::Disconnected) {
            self.screen_status = VideoStatus::Connecting;
            let _ = self.cmd_tx.try_send(Cmd::EnableScreen);
        }
    }

    #[cfg(target_os = "linux")]
    pub fn disconnect_screen(&mut self) {
        if !matches!(self.screen_status, VideoStatus::Disconnected) {
            self.screen_status = VideoStatus::Disconnected;
            let _ = self.cmd_tx.try_send(Cmd::DisableScreen);
        }
    }

    // ---- Poll ----------------------------------------------------------

    /// Дренирует update-канал: обновляет статусы, копит готовые стримы.
    /// Стримы забираются через `take_camera_stream()` / `take_screen_stream()`.
    /// Вызывается каждый кадр из `logic()`.
    pub fn poll(&mut self) {
        voxy_common::alloc_scope!("media::poll");
        while let Ok(update) = self.update_rx.try_recv() {
            match update {
                Update::AudioReady => {
                    self.audio_status = AudioStatus::Connected;
                }
                Update::AudioFailed(reason) => {
                    error!("audio failed: {reason}");
                    self.audio_status = AudioStatus::Disconnected;
                }
                #[cfg(not(target_arch = "wasm32"))]
                Update::CameraReady(stream) => {
                    self.camera_status = VideoStatus::Connected;
                    self.camera_stream = Some(stream);
                }
                #[cfg(not(target_arch = "wasm32"))]
                Update::CameraFailed(reason) => {
                    error!("camera failed: {reason}");
                    self.camera_status = VideoStatus::Disconnected;
                }
                #[cfg(target_os = "linux")]
                Update::ScreenReady(stream) => {
                    self.screen_status = VideoStatus::Connected;
                    self.screen_stream = Some(stream);
                }
                #[cfg(target_os = "linux")]
                Update::ScreenFailed(reason) => {
                    error!("screen failed: {reason}");
                    self.screen_status = VideoStatus::Disconnected;
                }
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn take_camera_stream(&mut self) -> Option<VideoStream> {
        self.camera_stream.take()
    }

    #[cfg(target_os = "linux")]
    pub fn take_screen_stream(&mut self) -> Option<VideoStream> {
        self.screen_stream.take()
    }
}

// ============================================================================
// Worker
// ============================================================================

async fn worker(mut cmd_rx: mpsc::Receiver<Cmd>, update_tx: mpsc::Sender<Update>, address: String) {
    let mut _client: Option<QuicClient> = None;
    let mut transport: Option<QuicTransport> = None;
    let mut audio: Option<AudioRig> = None;
    #[cfg(not(target_arch = "wasm32"))]
    let mut camera: Option<CameraRig> = None;
    #[cfg(target_os = "linux")]
    let mut screen: Option<ScreenRig> = None;

    while let Some(cmd) = cmd_rx.recv().await {
        match cmd {
            Cmd::EnableAudio => {
                if audio.is_some() {
                    continue;
                }
                if transport.is_none() {
                    let conn: core::result::Result<(QuicClient, QuicTransport), String> =
                        connect(address.clone())
                            .await
                            .map_err(|e| format!("connect: {e}"));
                    match conn {
                        Ok((c, s)) => {
                            _client = Some(c);
                            transport = Some(s);
                        }
                        Err(msg) => {
                            let _ = update_tx.send(Update::AudioFailed(msg)).await;
                            continue;
                        }
                    }
                }
                info!("audio: starting pipeline");
                let start: core::result::Result<AudioRig, String> =
                    run_audio(transport.as_ref().unwrap().clone())
                        .await
                        .map_err(|e| format!("{e}"));
                match start {
                    Ok(rig) => {
                        audio = Some(rig);
                        let _ = update_tx.send(Update::AudioReady).await;
                    }
                    Err(msg) => {
                        let _ = update_tx.send(Update::AudioFailed(msg)).await;
                    }
                }
            }

            Cmd::DisableAudio => {
                audio.take();
                info!("audio: stopped");
            }

            #[cfg(not(target_arch = "wasm32"))]
            Cmd::EnableCamera => {
                if camera.is_some() {
                    continue;
                }
                if transport.is_none() {
                    let conn: core::result::Result<(QuicClient, QuicTransport), String> =
                        connect(address.clone())
                            .await
                            .map_err(|e| format!("connect: {e}"));
                    match conn {
                        Ok((c, s)) => {
                            _client = Some(c);
                            transport = Some(s);
                        }
                        Err(msg) => {
                            let _ = update_tx.send(Update::CameraFailed(msg)).await;
                            continue;
                        }
                    }
                }
                info!("camera: starting pipeline");
                let start: core::result::Result<(CameraRig, VideoStream), String> =
                    run_camera(transport.as_ref().unwrap().clone())
                        .await
                        .map_err(|e| format!("{e}"));
                match start {
                    Ok((rig, stream)) => {
                        camera = Some(rig);
                        let _ = update_tx.send(Update::CameraReady(stream)).await;
                    }
                    Err(msg) => {
                        let _ = update_tx.send(Update::CameraFailed(msg)).await;
                    }
                }
            }

            #[cfg(not(target_arch = "wasm32"))]
            Cmd::DisableCamera => {
                camera.take();
                info!("camera: stopped");
            }

            #[cfg(target_os = "linux")]
            Cmd::EnableScreen => {
                if screen.is_some() {
                    continue;
                }
                if transport.is_none() {
                    let conn: core::result::Result<(QuicClient, QuicTransport), String> =
                        connect(address.clone())
                            .await
                            .map_err(|e| format!("connect: {e}"));
                    match conn {
                        Ok((c, s)) => {
                            _client = Some(c);
                            transport = Some(s);
                        }
                        Err(msg) => {
                            let _ = update_tx.send(Update::ScreenFailed(msg)).await;
                            continue;
                        }
                    }
                }
                info!("screen: starting pipeline");
                let start: core::result::Result<(ScreenRig, VideoStream), String> =
                    run_screen(transport.as_ref().unwrap().clone())
                        .await
                        .map_err(|e| format!("{e}"));
                match start {
                    Ok((rig, stream)) => {
                        screen = Some(rig);
                        let _ = update_tx.send(Update::ScreenReady(stream)).await;
                    }
                    Err(msg) => {
                        let _ = update_tx.send(Update::ScreenFailed(msg)).await;
                    }
                }
            }

            #[cfg(target_os = "linux")]
            Cmd::DisableScreen => {
                screen.take();
                info!("screen: stopped");
            }
        }
    }
}
