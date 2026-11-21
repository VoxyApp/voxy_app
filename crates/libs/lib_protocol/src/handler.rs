#![allow(async_fn_in_trait)]

use tracing::{debug, error};

// ========== ROLE TRAITS ==========

pub trait Role {}

pub struct ServerRole;
pub struct ClientRole;

impl Role for ServerRole {}
impl Role for ClientRole {}

// ========== MESSAGE HANDLER TRAIT (для типизированных сообщений) ==========

/// Handler for typed messages that are wrapped in Envelope
///
/// Use this for: Control, Chat, File, Notification, Presence, etc.
/// Messages are automatically deserialized from MessagePack.
pub trait Handler: Sized + Send + 'static {
    type Error: std::error::Error + Send;
    type Message: Send;

    /// Handle a typed message (already parsed from Envelope)
    /// Returns true if main loop should stop
    async fn handle(&mut self, message: Self::Message) -> Result<bool, Self::Error>;

    /// Handle a batch of messages (can be overridden for performance)
    async fn handle_batch(
        &mut self,
        messages: impl Iterator<Item = Self::Message>,
    ) -> Result<bool, Self::Error> {
        for message in messages {
            if self.handle(message).await? {
                return Ok(true);
            }
        }

        Ok(false)
    }

    /// Used for proper debugging messages
    fn display_name() -> &'static str {
        "Message Handler"
    }

    /// Receive message from reader
    async fn receive(&mut self) -> Result<Option<Self::Message>, Self::Error>;

    /// Main loop of handler
    async fn run_loop(mut self) {
        self.on_open().await;

        loop {
            match self.receive().await {
                Ok(Some(msg)) => match self.handle(msg).await {
                    Ok(true) => {
                        self.on_shutdown().await;
                        break;
                    }
                    Ok(false) => {}
                    Err(e) => {
                        if self.on_error(e).await {
                            self.on_shutdown().await;
                            break;
                        }
                    }
                },
                Ok(None) => break,
                Err(e) => {
                    if self.on_error(e).await {
                        self.on_shutdown().await;
                    }
                    break;
                }
            }
        }

        self.on_close().await;
    }

    /// Called when the stream is closed
    async fn on_close(&mut self) {
        debug!("{} closed", Self::display_name());
    }

    /// Called when handler is shutting down
    async fn on_shutdown(&mut self) {
        debug!("Shutting down {} gracefully", Self::display_name());
    }

    /// Called when the stream is opened
    async fn on_open(&mut self) {
        debug!("{} opened", Self::display_name());
    }

    /// Called when an error occurs
    /// Returns true if main loop should stopped
    async fn on_error(&mut self, error: Self::Error) -> bool {
        error!("{} error: {}", Self::display_name(), error);

        false
    }
}

/// Sync Handler for typed messages that are wrapped in Envelope
///
/// Use this for: Control, Chat, File, Notification, Presence, etc.
/// Messages are automatically deserialized from MessagePack.
pub trait HandlerSync: Sized + Send + 'static {
    type Error: std::error::Error + Send;
    type Message: Send;

    /// Handle a typed message (already parsed from Envelope)
    /// Returns true if main loop should stop
    fn handle(&mut self, message: Self::Message) -> Result<bool, Self::Error>;

    /// Handle a batch of messages (can be overridden for performance)
    fn handle_batch(
        &mut self,
        messages: impl Iterator<Item = Self::Message>,
    ) -> Result<bool, Self::Error> {
        for message in messages {
            if self.handle(message)? {
                return Ok(true);
            }
        }

        Ok(false)
    }

    /// Used for proper debugging messages
    fn display_name() -> &'static str {
        "Message Handler"
    }

    /// Receive message from reader
    fn receive(&mut self) -> Result<Option<Self::Message>, Self::Error>;

    /// Main loop of handler
    fn run_loop(mut self) {
        self.on_open();

        loop {
            match self.receive() {
                Ok(Some(msg)) => match self.handle(msg) {
                    Ok(true) => {
                        self.on_shutdown();
                        break;
                    }
                    Ok(false) => {}
                    Err(e) => {
                        if self.on_error(e) {
                            self.on_shutdown();
                            break;
                        }
                    }
                },
                Ok(None) => break,
                Err(e) => {
                    if self.on_error(e) {
                        self.on_shutdown();
                    }
                    break;
                }
            }
        }

        self.on_close();
    }

    /// Called when the stream is closed
    fn on_close(&mut self) {
        debug!("{} closed", Self::display_name());
    }

    /// Called when handler is shutting down
    fn on_shutdown(&mut self) {
        debug!("Shutting down {} gracefully", Self::display_name());
    }

    /// Called when the stream is opened
    fn on_open(&mut self) {
        debug!("{} opened", Self::display_name());
    }

    /// Called when an error occurs
    /// Returns true if main loop should stopped
    fn on_error(&mut self, error: Self::Error) -> bool {
        error!("{} error: {}", Self::display_name(), error);

        false
    }
}
