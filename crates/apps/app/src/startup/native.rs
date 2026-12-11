use app::message_runtime::MessageRuntime;
use app::storage::{CacheScope, DatabaseLocation, MessageCache};
use app::voxy_ui::VoxyApp;
use crossfire::oneshot::{TxOneshot, oneshot};
use eframe::egui;
use std::io;
use std::sync::{Arc, OnceLock};

pub(crate) fn run() -> app::Result<()> {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("debug,sqlx::query=warn"));

    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .without_time()
        .try_init()
        .map_err(|error| io::Error::other(error.to_string()))?;
    tracing::info!("SFU on address: {}", super::SFU_ADDRESS);

    // Build explicitly so runtime initialization failures reach main as errors.
    let executor = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    executor.block_on(launch())
}

async fn launch() -> app::Result<()> {
    let config =
        app::StartupConfig::from_args(std::env::args_os().skip(1)).map_err(io::Error::other)?;
    let paths = config.prepare_native_paths().map_err(io::Error::other)?;
    let repaint = Arc::new(OnceLock::new());
    let runtime = start_messages(&paths, Arc::clone(&repaint)).await?;
    let (sender, receiver) = oneshot();
    let window_result = run_window(runtime, sender, repaint);

    // Keep Tokio alive until the UI's shutdown task has drained accepted work.
    // Crossfire's receiver is a Future; recv() would block this thread instead.
    match receiver.await {
        Ok(result) => result.map_err(io::Error::other)?,
        // If app construction failed, there was no UI-owned shutdown task.
        Err(_) if window_result.is_err() => {}
        Err(error) => {
            return Err(io::Error::other(format!(
                "message runtime shutdown acknowledgement missing: {error}"
            ))
            .into());
        }
    }
    window_result?;
    Ok(())
}

async fn start_messages(
    paths: &app::StartupPaths,
    repaint: Arc<OnceLock<egui::Context>>,
) -> app::Result<MessageRuntime> {
    // Demo scope must stay stable across recovery. Real authentication must
    // supply a trusted tenant/account before either worker is created.
    let scope = CacheScope {
        tenant: [1; 16],
        account: [1; 16],
    };
    let server_cache = MessageCache::start(
        DatabaseLocation::File(paths.server_db().to_path_buf()),
        scope,
        1,
        8,
    )
    .map_err(io::Error::other)?;
    let server = app::message_server::native::FakeMessageServer::ready(server_cache)
        .await
        .map_err(io::Error::other)?;
    let client = MessageCache::start(
        DatabaseLocation::File(paths.client_db().to_path_buf()),
        scope,
        1,
        8,
    )
    .map_err(io::Error::other)?;
    MessageRuntime::start(client, server, move || {
        if let Some(ctx) = repaint.get() {
            ctx.request_repaint();
        }
    })
    .map_err(|error| io::Error::other(error).into())
}

fn run_window(
    runtime: MessageRuntime,
    shutdown: TxOneshot<Result<(), String>>,
    repaint: Arc<OnceLock<egui::Context>>,
) -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1480.0, 940.0])
            .with_title("Voxy Dock Demo"),
        glow_options: eframe::egui_glow::GlowConfiguration {
            vsync: true,
            hardware_acceleration: eframe::egui_glow::HardwareAcceleration::Preferred,
            shader_version: None,
        },
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        "Voxy Dock Demo",
        options,
        Box::new(move |cc| {
            // eframe calls this factory once; early worker wakeups need no repaint.
            let _ = repaint.set(cc.egui_ctx.clone());
            let mut app = VoxyApp::new(cc, super::SFU_ADDRESS.to_owned());
            app.attach_message_runtime(runtime, shutdown);
            Ok(Box::new(app))
        }),
    )
}
