//! Main Crate Error

use derive_more::derive::From;
use lib_protocol::{envelope::EnvelopeKind, CommandType, ServiceType};

pub type Result<T> = core::result::Result<T, Error>;

#[derive(Debug, From)]
pub enum Error {
    #[from]
    Encoder(lib_protocol::codec::CodecError),

    #[from]
    Protocol(lib_protocol::Error),

    // Ошибки подключения
    ConnectFailed(String),

    // Ошибки публикации
    PublishFailed(String),
    JetStreamPublishFailed(String),
    JetStreamAckFailed(String),

    // Ошибки подписки
    SubscribeFailed(String),

    // Ошибки стримов
    GetStreamFailed(String),
    CreateStreamFailed(String),
    CreateConsumerFailed(String),

    // Ошибки чтения
    FetchMessagesFailed(String),
    ReceiveMessageFailed(String),

    // Наши ошибки
    NoRoute(ServiceType, EnvelopeKind),
    InvalidHeader(String),
    Utf8Error(std::string::FromUtf8Error),
    IoError(std::io::Error),
    DeleteStream,
}

// region:    --- Error Boilerplate

impl core::fmt::Display for Error {
    fn fmt(&self, fmt: &mut core::fmt::Formatter) -> core::result::Result<(), core::fmt::Error> {
        match self {
            Error::Protocol(e) => write!(fmt, "Protocol error: {e}"),

            Error::ConnectFailed(msg) => write!(fmt, "Failed to connect to NATS: {}", msg),
            Error::PublishFailed(msg) => write!(fmt, "Failed to publish: {}", msg),
            Error::DeleteStream => write!(fmt, "Failed to delete stream"),
            Error::JetStreamPublishFailed(msg) => {
                write!(fmt, "Failed to publish to JetStream: {}", msg)
            }
            Error::JetStreamAckFailed(msg) => write!(fmt, "Failed to ack: {}", msg),
            Error::SubscribeFailed(msg) => write!(fmt, "Failed to subscribe: {}", msg),
            Error::GetStreamFailed(msg) => write!(fmt, "Failed to get stream: {}", msg),
            Error::CreateStreamFailed(msg) => write!(fmt, "Failed to create stream: {}", msg),
            Error::CreateConsumerFailed(msg) => write!(fmt, "Failed to create consumer: {}", msg),
            Error::FetchMessagesFailed(msg) => write!(fmt, "Failed to fetch messages: {}", msg),
            Error::ReceiveMessageFailed(msg) => write!(fmt, "Failed to receive message: {}", msg),
            Error::NoRoute(service, cmd) => write!(fmt, "No route for {:?}:{:?}", service, cmd),
            Error::InvalidHeader(msg) => write!(fmt, "Invalid header: {}", msg),
            Error::Utf8Error(e) => write!(fmt, "UTF-8 error: {}", e),
            Error::IoError(e) => write!(fmt, "IO error: {}", e),
            Error::Encoder(e) => write!(fmt, "Codec error: {}", e),
        }
    }
}

impl std::error::Error for Error {}

// endregion: --- Error Boilerplate
