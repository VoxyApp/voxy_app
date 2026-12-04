use app::message_runtime::MessageRuntime;
use app::message_server::web::StartupOptions;
use app::voxy_ui::VoxyApp;
use eframe::egui;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;

pub(crate) fn run() -> app::Result<()> {
    tracing_wasm::set_as_global_default();
    console_error_panic_hook::set_once();
    tracing::info!("SFU on address: {}", super::SFU_ADDRESS);

    // Browser startup must yield to the event loop while IndexedDB and eframe
    // initialize. Schedule a local task, not a Tokio runtime or a Rust Promise.
    js_sys::futures::spawn_local(async {
        if let Err(error) = launch().await {
            show_startup_error(&error);
        }
    });
    Ok(())
}

async fn launch() -> Result<(), String> {
    let options = StartupOptions::from_location()?;
    let repaint = Rc::new(RefCell::new(None::<egui::Context>));
    let wake = Rc::clone(&repaint);
    let runtime = MessageRuntime::start(options, move || {
        if let Some(ctx) = wake.borrow().as_ref() {
            ctx.request_repaint();
        }
    })
    .await?;
    let canvas = startup_canvas()?;
    eframe::WebRunner::new()
        .start(
            canvas,
            eframe::WebOptions::default(),
            Box::new(move |cc| {
                *repaint.borrow_mut() = Some(cc.egui_ctx.clone());
                let mut app = VoxyApp::new(cc, super::SFU_ADDRESS.to_owned());
                app.attach_browser_message_runtime(runtime);
                Ok(Box::new(app))
            }),
        )
        .await
        .map_err(|error| error.as_string().unwrap_or_else(|| format!("{error:?}")))
}

fn startup_canvas() -> Result<web_sys::HtmlCanvasElement, String> {
    let document = web_sys::window()
        .and_then(|window| window.document())
        .ok_or("browser document is unavailable")?;
    document
        .get_element_by_id("the_canvas_id")
        .ok_or("canvas the_canvas_id is missing")?
        .dyn_into::<web_sys::HtmlCanvasElement>()
        .map_err(|_| "the_canvas_id is not a canvas".to_owned())
}

fn show_startup_error(error: &str) {
    tracing::error!(%error, "browser startup failed");
    if let Some(element) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("startup-error"))
    {
        element.set_text_content(Some(error));
    }
}
