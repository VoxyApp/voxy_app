//! Main Crate Error

use lib_protocol::envelope::{EnvelopeKind, ServiceKind};
use thiserror::Error;

pub type Result<T> = core::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("Codec error: {0}")]
    Encoder(#[from] lib_protocol::codec::CodecError),

    #[error("Protocol error: {0}")]
    Protocol(#[from] lib_protocol::Error),

    #[error("NATS header error: {0}")]
    NatsHeader(#[from] crate::message::NatsHeaderError),

    #[error("Message header parse failed: {0}")]
    HeaderParse(String),

    // Ошибки подключения
    #[error("Failed to connect to NATS: {0}")]
    ConnectFailed(String),

    // Ошибки публикации
    #[error("Failed to publish: {0}")]
    PublishFailed(String),

    #[error("Failed to publish to JetStream: {0}")]
    JetStreamPublishFailed(String),

    #[error("Failed to ack: {0}")]
    JetStreamAckFailed(String),

    // Ошибки подписки
    #[error("Failed to subscribe: {0}")]
    SubscribeFailed(String),

    // Ошибки стримов
    #[error("Failed to get stream: {0}")]
    GetStreamFailed(String),

    #[error("Failed to create stream: {0}")]
    CreateStreamFailed(String),

    #[error("Failed to create consumer: {0}")]
    CreateConsumerFailed(String),

    // Ошибки чтения
    #[error("Failed to fetch messages: {0}")]
    FetchMessagesFailed(String),

    #[error("Failed to receive message: {0}")]
    ReceiveMessageFailed(String),

    // Наши ошибки
    #[error("No route for {0:?}:{1:?}")]
    NoRoute(ServiceKind, EnvelopeKind),

    #[error("Invalid header: {0}")]
    InvalidHeader(String),

    #[error("UTF-8 error: {0}")]
    Utf8Error(std::string::FromUtf8Error),

    #[error("IO error: {0}")]
    IoError(std::io::Error),

    #[error("Failed to delete stream")]
    DeleteStream,
}
