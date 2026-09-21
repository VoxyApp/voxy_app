use std::thread;
use tracing::{error, info};
use vibraudio::core::Channels;
use vibraudio::thread::Priority;

#[cfg(target_os = "windows")]
use vibraudio::thread::MmcssValue;

// ============================================================
// БАЗОВЫЙ ТРЕЙТ (синхронный, как Handler)
// ============================================================

pub trait AudioComponent: Sized + Send + 'static {
    type Error: std::error::Error + Send + Sync;

    /// Синхронный запуск (блокирует поток)
    fn run(&mut self) -> std::result::Result<(), Self::Error>;

    fn stop(&mut self);
    fn is_running(&self) -> bool;

    fn display_name() -> &'static str {
        "Audio Component"
    }

    /// Запуск в отдельном потоке (как Handler::run_loop)
    fn spawn(
        mut self,
        priority: Priority,
        #[cfg(target_os = "windows")] mmcss_value: MmcssValue,
    ) -> thread::JoinHandle<()>
    where
        Self: Sized,
    {
        thread::spawn(move || {
            let _handle = vibraudio::thread::configure_audio_thread(
                priority,
                #[cfg(target_os = "windows")]
                mmcss_value,
            );

            info!(
                "{} started with priority {}",
                Self::display_name(),
                priority.as_str()
            );

            if let Err(e) = self.run() {
                error!("{} error: {}", Self::display_name(), e);
            }

            info!("{} stopped", Self::display_name());
        })
    }
}

// ============================================================
// ТРЕЙТ ДЛЯ PUBLISHER
// ============================================================

pub trait AudioPublisherTrait: AudioComponent {
    fn sample_rate(&self) -> u32;
    fn channels(&self) -> Channels;
}
