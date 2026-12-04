//! Единый контроллер: одна QUIC-сессия, три независимых pipeline'а
//! (audio, camera, screen). Сессия создаётся при первом `Enable*`
//! и переиспользуется остальными, пока есть активные или ожидающие pipeline'ы.

use crossfire::{TryRecvError, TrySendError, mpsc};
#[cfg(not(target_arch = "wasm32"))]
use lib_media::video::kind::VideoStream;
use lib_transport::quic::QuicClient;
use lib_transport::quic::transport::QuicTransport;
use lib_transport::StreamTransport;
use lib_utils::runtime::tokio;
use std::sync::Arc;

type CommandTx = crossfire::MAsyncTx<mpsc::Array<Cmd>>;
type CommandRx = crossfire::AsyncRx<mpsc::Array<Cmd>>;
type UpdateTx = crossfire::MAsyncTx<mpsc::Array<WorkerUpdate>>;
type UpdateRx = crossfire::AsyncRx<mpsc::Array<WorkerUpdate>>;

// Pointer identity cannot wrap or be reused while a late update still owns it.
type Generation = Arc<()>;

#[derive(Default)]
struct DesiredState {
    generation: Option<Generation>,
    // Preserve stop before a newer start even when the command queue is full.
    stop: Option<Cmd>,
    pending: Option<Cmd>,
}

impl DesiredState {
    fn accepts(&self, generation: &Generation) -> bool {
        self.generation
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, generation))
    }

    fn flush(&mut self, tx: &CommandTx) -> bool {
        if let Some(command) = self.stop.take() {
            match tx.try_send(command) {
                Ok(()) => {}
                Err(TrySendError::Full(command)) => {
                    self.stop = Some(command);
                    return true;
                }
                Err(TrySendError::Disconnected(_)) => return false,
            }
        }
        let Some(command) = self.pending.take() else {
            return true;
        };
        match tx.try_send(command) {
            Ok(()) => true,
            Err(TrySendError::Full(command)) => {
                self.pending = Some(command);
                true
            }
            Err(TrySendError::Disconnected(_)) => false,
        }
    }
}

struct WorkerUpdate {
    generation: Generation,
    event: Update,
}

impl WorkerUpdate {
    fn new(generation: &Generation, event: Update) -> Self {
        Self {
            // The queued update must keep its attempt identity alive.
            generation: Arc::clone(generation),
            event,
        }
    }
}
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
    EnableAudio(Generation),
    DisableAudio,
    #[cfg(not(target_arch = "wasm32"))]
    EnableCamera(Generation),
    #[cfg(not(target_arch = "wasm32"))]
    DisableCamera,
    #[cfg(target_os = "linux")]
    EnableScreen(Generation),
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
    cmd_tx: CommandTx,
    update_rx: UpdateRx,
    audio_request: DesiredState,
    #[cfg(not(target_arch = "wasm32"))]
    camera_request: DesiredState,
    #[cfg(target_os = "linux")]
    screen_request: DesiredState,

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

    worker_handle: tokio::task::JoinHandle<()>,
}

impl MediaController {
    pub fn spawn(address: String) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::bounded_async::<Cmd>(8);
        let (update_tx, update_rx) = mpsc::bounded_async::<WorkerUpdate>(8);

        let worker_handle = tokio::spawn(worker(cmd_rx, update_tx, address));

        Self {
            cmd_tx,
            update_rx,
            worker_handle,
            audio_request: DesiredState::default(),
            #[cfg(not(target_arch = "wasm32"))]
            camera_request: DesiredState::default(),
            #[cfg(target_os = "linux")]
            screen_request: DesiredState::default(),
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
            let generation = Arc::new(());
            // The controller and queued command share this attempt's identity.
            self.audio_request.generation = Some(Arc::clone(&generation));
            self.audio_request.pending = Some(Cmd::EnableAudio(generation));
            self.flush_commands();
        }
    }

    pub fn disconnect_audio(&mut self) {
        if !matches!(self.audio_status, AudioStatus::Disconnected) {
            self.audio_status = AudioStatus::Disconnected;
            self.audio_request.generation = None;
            self.audio_request.pending = None;
            self.audio_request.stop = Some(Cmd::DisableAudio);
            self.flush_commands();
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
            let generation = Arc::new(());
            // The controller and queued command share this attempt's identity.
            self.camera_request.generation = Some(Arc::clone(&generation));
            self.camera_request.pending = Some(Cmd::EnableCamera(generation));
            self.flush_commands();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn disconnect_camera(&mut self) {
        self.camera_stream = None;
        if !matches!(self.camera_status, VideoStatus::Disconnected) {
            self.camera_status = VideoStatus::Disconnected;
            self.camera_request.generation = None;
            self.camera_request.pending = None;
            self.camera_request.stop = Some(Cmd::DisableCamera);
            self.flush_commands();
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
            let generation = Arc::new(());
            // The controller and queued command share this attempt's identity.
            self.screen_request.generation = Some(Arc::clone(&generation));
            self.screen_request.pending = Some(Cmd::EnableScreen(generation));
            self.flush_commands();
        }
    }

    #[cfg(target_os = "linux")]
    pub fn disconnect_screen(&mut self) {
        self.screen_stream = None;
        if !matches!(self.screen_status, VideoStatus::Disconnected) {
            self.screen_status = VideoStatus::Disconnected;
            self.screen_request.generation = None;
            self.screen_request.pending = None;
            self.screen_request.stop = Some(Cmd::DisableScreen);
            self.flush_commands();
        }
    }

    // ---- Poll ----------------------------------------------------------

    /// Дренирует update-канал: обновляет статусы, копит готовые стримы.
    /// Стримы забираются через `take_camera_stream()` / `take_screen_stream()`.
    /// Вызывается каждый кадр из `logic()`.
    pub fn poll(&mut self) {
        voxy_common::alloc_scope!("media::poll");
        self.flush_commands();
        loop {
            let update = match self.update_rx.try_recv() {
                Ok(update) => update,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.worker_closed();
                    break;
                }
            };
            let accepted = match &update.event {
                Update::AudioReady | Update::AudioFailed(_) => {
                    self.audio_request.accepts(&update.generation)
                }
                #[cfg(not(target_arch = "wasm32"))]
                Update::CameraReady(_) | Update::CameraFailed(_) => {
                    self.camera_request.accepts(&update.generation)
                }
                #[cfg(target_os = "linux")]
                Update::ScreenReady(_) | Update::ScreenFailed(_) => {
                    self.screen_request.accepts(&update.generation)
                }
            };
            if !accepted {
                continue;
            }
            match update.event {
                Update::AudioReady => {
                    self.audio_status = AudioStatus::Connected;
                }
                Update::AudioFailed(reason) => {
                    error!("audio failed: {reason}");
                    self.audio_status = AudioStatus::Disconnected;
                    self.audio_request.generation = None;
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
                    self.camera_request.generation = None;
                    self.camera_stream = None;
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
                    self.screen_request.generation = None;
                    self.screen_stream = None;
                }
            }
        }
    }

    fn flush_commands(&mut self) {
        let mut open = self.audio_request.flush(&self.cmd_tx);
        #[cfg(not(target_arch = "wasm32"))]
        {
            open &= self.camera_request.flush(&self.cmd_tx);
        }
        #[cfg(target_os = "linux")]
        {
            open &= self.screen_request.flush(&self.cmd_tx);
        }
        if !open {
            self.worker_closed();
        }
    }

    fn worker_closed(&mut self) {
        self.audio_status = AudioStatus::Disconnected;
        self.audio_request = DesiredState::default();
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.camera_status = VideoStatus::Disconnected;
            self.camera_request = DesiredState::default();
            self.camera_stream = None;
        }
        #[cfg(target_os = "linux")]
        {
            self.screen_status = VideoStatus::Disconnected;
            self.screen_request = DesiredState::default();
            self.screen_stream = None;
        }
        self.worker_handle.abort();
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

impl Drop for MediaController {
    fn drop(&mut self) {
        // Dropping a JoinHandle detaches it; abort also cancels blocked startup/send futures.
        self.worker_handle.abort();
    }
}

fn take_idle_session<T>(
    session: &mut Option<T>,
    has_tracks: bool,
    has_pending_command: bool,
) -> Option<T> {
    if has_tracks || has_pending_command {
        None
    } else {
        session.take()
    }
}

async fn worker(mut cmd_rx: CommandRx, update_tx: UpdateTx, address: String) {
    let mut session: Option<(QuicClient, QuicTransport)> = None;
    let mut pending_command = None;
    let mut audio: Option<AudioRig> = None;
    #[cfg(not(target_arch = "wasm32"))]
    let mut camera: Option<CameraRig> = None;
    #[cfg(target_os = "linux")]
    let mut screen: Option<ScreenRig> = None;

    loop {
        let cmd = if let Some(cmd) = pending_command.take() {
            cmd
        } else if let Ok(cmd) = cmd_rx.recv().await {
            cmd
        } else {
            break;
        };
        match cmd {
            Cmd::EnableAudio(generation) => {
                // Always release the old rig before starting a new generation.
                audio.take();
                if session.is_none() {
                    let conn: core::result::Result<(QuicClient, QuicTransport), String> =
                        connect(address.clone())
                            .await
                            .map_err(|e| format!("connect: {e}"));
                    match conn {
                        Ok(connection) => session = Some(connection),
                        Err(msg) => {
                            if update_tx
                                .send(WorkerUpdate::new(&generation, Update::AudioFailed(msg)))
                                .await
                                .is_err()
                            {
                                return;
                            }
                            continue;
                        }
                    }
                }
                info!("audio: starting pipeline");
                let Some((_, session)) = session.as_ref() else {
                    continue;
                };
                // Pipeline tasks need an owned handle to the shared QUIC transport.
                let start: core::result::Result<AudioRig, String> =
                    run_audio(session.clone()).await.map_err(|e| format!("{e}"));
                match start {
                    Ok(rig) => {
                        audio = Some(rig);
                        if update_tx
                            .send(WorkerUpdate::new(&generation, Update::AudioReady))
                            .await
                            .is_err()
                        {
                            return;
                        }
                    }
                    Err(msg) => {
                        if update_tx
                            .send(WorkerUpdate::new(&generation, Update::AudioFailed(msg)))
                            .await
                            .is_err()
                        {
                            return;
                        }
                    }
                }
            }

            Cmd::DisableAudio => {
                audio.take();
                info!("audio: stopped");
            }

            #[cfg(not(target_arch = "wasm32"))]
            Cmd::EnableCamera(generation) => {
                camera.take();
                if session.is_none() {
                    let conn: core::result::Result<(QuicClient, QuicTransport), String> =
                        connect(address.clone())
                            .await
                            .map_err(|e| format!("connect: {e}"));
                    match conn {
                        Ok(connection) => session = Some(connection),
                        Err(msg) => {
                            if update_tx
                                .send(WorkerUpdate::new(&generation, Update::CameraFailed(msg)))
                                .await
                                .is_err()
                            {
                                return;
                            }
                            continue;
                        }
                    }
                }
                info!("camera: starting pipeline");
                let Some((_, session)) = session.as_ref() else {
                    continue;
                };
                // Pipeline tasks need an owned handle to the shared QUIC transport.
                let start: core::result::Result<(CameraRig, VideoStream), String> =
                    run_camera(session.clone())
                        .await
                        .map_err(|e| format!("{e}"));
                match start {
                    Ok((rig, stream)) => {
                        camera = Some(rig);
                        if update_tx
                            .send(WorkerUpdate::new(&generation, Update::CameraReady(stream)))
                            .await
                            .is_err()
                        {
                            return;
                        }
                    }
                    Err(msg) => {
                        if update_tx
                            .send(WorkerUpdate::new(&generation, Update::CameraFailed(msg)))
                            .await
                            .is_err()
                        {
                            return;
                        }
                    }
                }
            }

            #[cfg(not(target_arch = "wasm32"))]
            Cmd::DisableCamera => {
                camera.take();
                info!("camera: stopped");
            }

            #[cfg(target_os = "linux")]
            Cmd::EnableScreen(generation) => {
                screen.take();
                if session.is_none() {
                    let conn: core::result::Result<(QuicClient, QuicTransport), String> =
                        connect(address.clone())
                            .await
                            .map_err(|e| format!("connect: {e}"));
                    match conn {
                        Ok(connection) => session = Some(connection),
                        Err(msg) => {
                            if update_tx
                                .send(WorkerUpdate::new(&generation, Update::ScreenFailed(msg)))
                                .await
                                .is_err()
                            {
                                return;
                            }
                            continue;
                        }
                    }
                }
                info!("screen: starting pipeline");
                let Some((_, session)) = session.as_ref() else {
                    continue;
                };
                // Pipeline tasks need an owned handle to the shared QUIC transport.
                let start: core::result::Result<(ScreenRig, VideoStream), String> =
                    run_screen(session.clone())
                        .await
                        .map_err(|e| format!("{e}"));
                match start {
                    Ok((rig, stream)) => {
                        screen = Some(rig);
                        if update_tx
                            .send(WorkerUpdate::new(&generation, Update::ScreenReady(stream)))
                            .await
                            .is_err()
                        {
                            return;
                        }
                    }
                    Err(msg) => {
                        if update_tx
                            .send(WorkerUpdate::new(&generation, Update::ScreenFailed(msg)))
                            .await
                            .is_err()
                        {
                            return;
                        }
                    }
                }
            }

            #[cfg(target_os = "linux")]
            Cmd::DisableScreen => {
                screen.take();
                info!("screen: stopped");
            }
        }

        // Startup is serial: a stale successful rig stays owned until its queued
        // disable runs. Never close underneath another rig or a queued startup.
        pending_command = cmd_rx.try_recv().ok();
        let has_tracks = audio.is_some();
        #[cfg(not(target_arch = "wasm32"))]
        let has_tracks = has_tracks || camera.is_some();
        #[cfg(target_os = "linux")]
        let has_tracks = has_tracks || screen.is_some();
        if let Some((_client, transport)) =
            take_idle_session(&mut session, has_tracks, pending_command.is_some())
        {
            if let Err(reason) = transport.close(0, "last media track stopped").await {
                error!("media session close failed: {reason}");
            }
            // Keep the client alive until the transport has been closed.
            info!("media: idle SFU session closed");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_utils::test::tokio_target_test;

    fn fixture() -> (MediaController, CommandRx, UpdateTx) {
        let (cmd_tx, cmd_rx) = mpsc::bounded_async(1);
        let (update_tx, update_rx) = mpsc::bounded_async(8);
        let controller = MediaController {
            cmd_tx,
            update_rx,
            audio_request: DesiredState::default(),
            #[cfg(not(target_arch = "wasm32"))]
            camera_request: DesiredState::default(),
            #[cfg(target_os = "linux")]
            screen_request: DesiredState::default(),
            audio_status: AudioStatus::Disconnected,
            #[cfg(not(target_arch = "wasm32"))]
            camera_status: VideoStatus::Disconnected,
            #[cfg(target_os = "linux")]
            screen_status: VideoStatus::Disconnected,
            #[cfg(not(target_arch = "wasm32"))]
            camera_stream: None,
            #[cfg(target_os = "linux")]
            screen_stream: None,
            worker_handle: tokio::spawn(std::future::pending()),
        };
        (controller, cmd_rx, update_tx)
    }

    fn audio_generation(rx: &CommandRx) -> Generation {
        match rx.try_recv() {
            Ok(Cmd::EnableAudio(generation)) => generation,
            _ => panic!("expected audio enable"),
        }
    }

    #[test]
    fn idle_session_releases_both_handles_only_after_last_track() {
        let client = Arc::new(());
        let transport = Arc::new(());
        let client_weak = Arc::downgrade(&client);
        let transport_weak = Arc::downgrade(&transport);
        let mut session = Some((client, transport));
        let mut tracks = [Some(()), Some(()), Some(())];

        for index in 0..tracks.len() {
            assert!(
                take_idle_session(&mut session, tracks.iter().any(Option::is_some), false)
                    .is_none()
            );
            tracks[index] = None;
            assert!(client_weak.upgrade().is_some());
            assert!(transport_weak.upgrade().is_some());
        }
        drop(take_idle_session(&mut session, false, false));
        assert!(session.is_none());
        assert!(client_weak.upgrade().is_none());
        assert!(transport_weak.upgrade().is_none());
    }

    #[test]
    fn pending_start_retains_session_and_failed_last_start_releases_it() {
        let resource = Arc::new(());
        let weak = Arc::downgrade(&resource);
        let mut session = Some(resource);
        assert!(take_idle_session(&mut session, false, true).is_none());
        assert!(weak.upgrade().is_some());
        // A failed serial startup leaves no rig and no further command.
        drop(take_idle_session(&mut session, false, false));
        assert!(weak.upgrade().is_none());
        assert!(take_idle_session(&mut session, false, false).is_none());
    }

    #[test]
    fn stale_startup_rig_is_owned_until_disable_before_session_release() {
        let resource = Arc::new(());
        let weak = Arc::downgrade(&resource);
        let mut session = Some(resource);
        let rig_resource = Arc::new(());
        let rig_weak = Arc::downgrade(&rig_resource);
        let mut rig = Some(rig_resource);
        // A late ready update may be rejected by the controller, but the worker
        // must still own its rig while the disable command is waiting.
        assert!(take_idle_session(&mut session, rig.is_some(), true).is_none());
        drop(rig.take());
        assert!(rig_weak.upgrade().is_none());
        drop(take_idle_session(&mut session, rig.is_some(), false));
        assert!(weak.upgrade().is_none());
    }

    #[tokio_target_test]
    async fn full_queue_retries_enable_and_disable() {
        let (mut controller, rx, _updates) = fixture();
        assert!(controller.cmd_tx.try_send(Cmd::DisableAudio).is_ok());
        controller.request_audio_connect();
        assert!(controller.audio_request.pending.is_some());
        assert!(matches!(rx.try_recv(), Ok(Cmd::DisableAudio)));
        controller.poll();
        let _generation = audio_generation(&rx);
        assert!(controller.audio_request.pending.is_none());

        assert!(controller.cmd_tx.try_send(Cmd::DisableAudio).is_ok());
        controller.disconnect_audio();
        assert!(controller.audio_request.stop.is_some());
        assert!(matches!(rx.try_recv(), Ok(Cmd::DisableAudio)));
        controller.poll();
        assert!(matches!(rx.try_recv(), Ok(Cmd::DisableAudio)));
        assert!(controller.audio_request.stop.is_none());
    }

    #[tokio_target_test]
    async fn stop_start_with_full_queue_preserves_disable_before_new_generation() {
        let (mut controller, rx, _updates) = fixture();
        controller.request_audio_connect();
        let old = audio_generation(&rx);
        assert!(controller.cmd_tx.try_send(Cmd::DisableAudio).is_ok());
        controller.disconnect_audio();
        controller.request_audio_connect();
        assert!(controller.audio_request.stop.is_some());
        assert!(controller.audio_request.pending.is_some());
        assert!(matches!(rx.try_recv(), Ok(Cmd::DisableAudio)));
        controller.poll();
        assert!(matches!(rx.try_recv(), Ok(Cmd::DisableAudio)));
        assert!(controller.audio_request.pending.is_some());
        controller.poll();
        let new = audio_generation(&rx);
        assert!(!Arc::ptr_eq(&old, &new));
        assert!(controller.audio_request.stop.is_none());
        assert!(controller.audio_request.pending.is_none());
    }

    #[tokio_target_test]
    async fn late_ready_and_failed_do_not_resurrect_or_replace_new_attempt() {
        let (mut controller, rx, updates) = fixture();
        controller.request_audio_connect();
        let old = audio_generation(&rx);
        controller.disconnect_audio();
        assert!(matches!(rx.try_recv(), Ok(Cmd::DisableAudio)));
        assert!(
            updates
                .try_send(WorkerUpdate::new(&old, Update::AudioReady))
                .is_ok()
        );
        controller.poll();
        assert_eq!(controller.audio_status(), AudioStatus::Disconnected);

        controller.request_audio_connect();
        let new = audio_generation(&rx);
        for event in [
            Update::AudioReady,
            Update::AudioFailed("old failure".into()),
        ] {
            assert!(updates.try_send(WorkerUpdate::new(&old, event)).is_ok());
        }
        controller.poll();
        assert_eq!(controller.audio_status(), AudioStatus::Connecting);
        assert!(
            updates
                .try_send(WorkerUpdate::new(&new, Update::AudioReady))
                .is_ok()
        );
        controller.poll();
        assert_eq!(controller.audio_status(), AudioStatus::Connected);
    }

    #[tokio_target_test]
    async fn closed_command_channel_resets_requests_and_status() {
        let (mut controller, rx, _updates) = fixture();
        drop(rx);
        controller.request_audio_connect();
        assert_eq!(controller.audio_status(), AudioStatus::Disconnected);
        assert!(controller.audio_request.generation.is_none());
        assert!(controller.audio_request.pending.is_none());
        assert!(controller.audio_request.stop.is_none());
    }

    #[tokio_target_test]
    async fn closed_update_channel_resets_active_state() {
        let (mut controller, rx, updates) = fixture();
        controller.request_audio_connect();
        let _generation = audio_generation(&rx);
        drop(updates);
        controller.poll();
        assert_eq!(controller.audio_status(), AudioStatus::Disconnected);
        assert!(controller.audio_request.generation.is_none());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn camera_stop_clears_stream_and_rejects_late_ready_and_failed() {
        let (mut controller, rx, updates) = fixture();
        controller.request_camera_connect();
        let old = match rx.try_recv() {
            Ok(Cmd::EnableCamera(generation)) => generation,
            _ => panic!("expected camera enable"),
        };
        let (_tx, stream) = crossfire::spsc::bounded_blocking(1);
        assert!(
            updates
                .try_send(WorkerUpdate::new(&old, Update::CameraReady(stream)))
                .is_ok()
        );
        controller.poll();
        assert!(controller.camera_stream.is_some());
        controller.disconnect_camera();
        assert!(controller.take_camera_stream().is_none());
        assert!(matches!(rx.try_recv(), Ok(Cmd::DisableCamera)));
        controller.request_camera_connect();
        let new = match rx.try_recv() {
            Ok(Cmd::EnableCamera(generation)) => generation,
            _ => panic!("expected camera enable"),
        };
        let (_tx, stream) = crossfire::spsc::bounded_blocking(1);
        assert!(
            updates
                .try_send(WorkerUpdate::new(&old, Update::CameraReady(stream)))
                .is_ok()
        );
        assert!(
            updates
                .try_send(WorkerUpdate::new(
                    &old,
                    Update::CameraFailed("stale".into())
                ))
                .is_ok()
        );
        controller.poll();
        assert_eq!(controller.camera_status(), VideoStatus::Connecting);
        assert!(controller.take_camera_stream().is_none());
        let (_tx, stream) = crossfire::spsc::bounded_blocking(1);
        assert!(
            updates
                .try_send(WorkerUpdate::new(&new, Update::CameraReady(stream)))
                .is_ok()
        );
        controller.poll();
        assert!(controller.take_camera_stream().is_some());
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn screen_stop_clears_stream_and_rejects_stale_updates() {
        let (mut controller, rx, updates) = fixture();
        controller.request_screen_connect();
        let old = match rx.try_recv() {
            Ok(Cmd::EnableScreen(generation)) => generation,
            _ => panic!("expected screen enable"),
        };
        let (_tx, stream) = crossfire::spsc::bounded_blocking(1);
        assert!(
            updates
                .try_send(WorkerUpdate::new(&old, Update::ScreenReady(stream)))
                .is_ok()
        );
        controller.poll();
        assert!(controller.screen_stream.is_some());
        controller.disconnect_screen();
        assert!(controller.take_screen_stream().is_none());
        assert!(matches!(rx.try_recv(), Ok(Cmd::DisableScreen)));
        controller.request_screen_connect();
        assert!(matches!(rx.try_recv(), Ok(Cmd::EnableScreen(_))));
        let (_tx, stream) = crossfire::spsc::bounded_blocking(1);
        assert!(
            updates
                .try_send(WorkerUpdate::new(&old, Update::ScreenReady(stream)))
                .is_ok()
        );
        assert!(
            updates
                .try_send(WorkerUpdate::new(
                    &old,
                    Update::ScreenFailed("stale".into())
                ))
                .is_ok()
        );
        controller.poll();
        assert_eq!(controller.screen_status(), VideoStatus::Connecting);
        assert!(controller.take_screen_stream().is_none());
    }

    // Requires native Tokio scheduling: yield_now must process the aborted worker's drop.
    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn controller_drop_cancels_blocked_worker_and_drops_owned_resources() {
        let (mut controller, _rx, _updates) = fixture();
        controller.worker_handle.abort();
        let resource = Arc::new(());
        let weak = Arc::downgrade(&resource);
        let (started_tx, started_rx) = crossfire::oneshot::oneshot();
        controller.worker_handle = tokio::spawn(async move {
            let _resource = resource;
            started_tx.send(());
            std::future::pending::<()>().await;
        });
        assert!(started_rx.await.is_ok());
        drop(controller);
        tokio::task::yield_now().await;
        assert!(weak.upgrade().is_none());
    }
}
