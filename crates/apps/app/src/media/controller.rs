//! Единый контроллер: одна QUIC-сессия, два независимых pipeline'а.
//! Сессия создаётся при первом `Enable*` и переиспользуется вторым.

use lib_media::video::kind::VideoStream;
use lib_quic::Session;
use tokio::sync::mpsc;
use tracing::{error, info};

use super::audio::{AudioRig, run_audio};
use super::connection::connect;
use super::video::{VideoRig, run_video};

use lib_quic::client::QuicClient;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AudioStatus {
    Disconnected,
    Connecting,
    Connected,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VideoStatus {
    Disconnected,
    Connecting,
    Connected,
}

enum Cmd {
    EnableAudio,
    DisableAudio,
    EnableVideo,
    DisableVideo,
}

enum Update {
    AudioReady,
    AudioFailed(String),
    VideoReady(VideoStream),
    VideoFailed(String),
}

pub struct MediaController {
    cmd_tx: mpsc::Sender<Cmd>,
    update_rx: mpsc::Receiver<Update>,

    audio_status: AudioStatus,
    video_status: VideoStatus,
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
            video_status: VideoStatus::Disconnected,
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

    // ---- Video ---------------------------------------------------------

    pub fn video_status(&self) -> VideoStatus {
        self.video_status
    }

    pub fn video_is_connected(&self) -> bool {
        matches!(self.video_status, VideoStatus::Connected)
    }

    pub fn request_video_connect(&mut self) {
        if matches!(self.video_status, VideoStatus::Disconnected) {
            self.video_status = VideoStatus::Connecting;
            let _ = self.cmd_tx.try_send(Cmd::EnableVideo);
        }
    }

    pub fn disconnect_video(&mut self) {
        if !matches!(self.video_status, VideoStatus::Disconnected) {
            self.video_status = VideoStatus::Disconnected;
            let _ = self.cmd_tx.try_send(Cmd::DisableVideo);
        }
    }

    // ---- Poll ----------------------------------------------------------

    /// Поллится из `logic()`. Возвращает `Some(stream)`, если видео готово
    /// и нужно передать stream в `VideoUiState`.
    pub fn poll(&mut self) -> Option<VideoStream> {
        let mut stream_to_return = None;

        while let Ok(update) = self.update_rx.try_recv() {
            match update {
                Update::AudioReady => {
                    self.audio_status = AudioStatus::Connected;
                }
                Update::AudioFailed(reason) => {
                    error!("audio failed: {reason}");
                    self.audio_status = AudioStatus::Disconnected;
                }
                Update::VideoReady(stream) => {
                    self.video_status = VideoStatus::Connected;
                    stream_to_return = Some(stream);
                }
                Update::VideoFailed(reason) => {
                    error!("video failed: {reason}");
                    self.video_status = VideoStatus::Disconnected;
                }
            }
        }

        stream_to_return
    }
}

// ============================================================================
// Worker — держит сессию и оба rig'а, обрабатывает команды последовательно
// ============================================================================

async fn worker(mut cmd_rx: mpsc::Receiver<Cmd>, update_tx: mpsc::Sender<Update>, address: String) {
    let mut _client: Option<QuicClient> = None;
    let mut session: Option<Session> = None;
    let mut audio: Option<AudioRig> = None;
    let mut video: Option<VideoRig> = None;

    while let Some(cmd) = cmd_rx.recv().await {
        match cmd {
            Cmd::EnableAudio => {
                if audio.is_some() {
                    continue;
                }

                if session.is_none() {
                    // convert app::Error -> String BEFORE the match
                    let conn: core::result::Result<(QuicClient, Session), String> =
                        connect(address.clone())
                            .await
                            .map_err(|e| format!("connect: {e}"));

                    match conn {
                        Ok((c, s)) => {
                            _client = Some(c);
                            session = Some(s);
                        }
                        Err(msg) => {
                            // msg: String — Send, held safely across await
                            let _ = update_tx.send(Update::AudioFailed(msg)).await;
                            continue;
                        }
                    }
                }

                info!("audio: starting pipeline");
                let start: core::result::Result<AudioRig, String> =
                    run_audio(session.as_ref().unwrap().clone())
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

            Cmd::EnableVideo => {
                if video.is_some() {
                    continue;
                }

                if session.is_none() {
                    let conn: core::result::Result<(QuicClient, Session), String> =
                        connect(address.clone())
                            .await
                            .map_err(|e| format!("connect: {e}"));

                    match conn {
                        Ok((c, s)) => {
                            _client = Some(c);
                            session = Some(s);
                        }
                        Err(msg) => {
                            let _ = update_tx.send(Update::VideoFailed(msg)).await;
                            continue;
                        }
                    }
                }

                info!("video: starting pipeline");
                let start: core::result::Result<(VideoRig, VideoStream), String> =
                    run_video(session.as_ref().unwrap().clone())
                        .await
                        .map_err(|e| format!("{e}"));

                match start {
                    Ok((rig, stream)) => {
                        video = Some(rig);
                        let _ = update_tx.send(Update::VideoReady(stream)).await;
                    }
                    Err(msg) => {
                        let _ = update_tx.send(Update::VideoFailed(msg)).await;
                    }
                }
            }

            Cmd::DisableVideo => {
                video.take();
                info!("video: stopped");
            }
        }
    }
}
