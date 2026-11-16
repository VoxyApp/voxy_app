#![allow(async_fn_in_trait)]

use bytes::Bytes;
use futures::{StreamExt, TryStreamExt};
use lib_protocol::handler::Handler;
use tracing::error;

use crate::{
    Error, NatsClient, Result,
    message::{Core, JetStream, NatsMessage},
};

pub trait CoreMessageHandler: Sized + Send + Sync + 'static {
    async fn handle(&mut self, msg: NatsMessage<Bytes, Core>) -> Result<()>;
}

pub trait JetStreamMessageHandler: Sized + Send + Sync + 'static {
    async fn handle(&mut self, msg: NatsMessage<Bytes, JetStream>) -> Result<()>;
}

// ========== JETSTREAM CONSUMER ==========
pub struct JsConsumer<H: JetStreamMessageHandler> {
    #[allow(unused)]
    name: String,
    handler: H,
    consumer: async_nats::jetstream::consumer::PullConsumer,
    ctx: async_nats::jetstream::Context,
    stream_name: String,
    durable_name: String,
}

impl<H: JetStreamMessageHandler> JsConsumer<H> {
    pub async fn new(
        name: &str,
        nats: NatsClient,
        stream_name: &str,
        filter_subject: &'static str,
        durable_name: &str,
        handler: H,
    ) -> Result<Self> {
        let stream = nats
            .js()
            .get_stream(stream_name)
            .await
            .map_err(|e| Error::GetStreamFailed(e.to_string()))?;

        let consumer = stream
            .get_or_create_consumer(
                durable_name,
                async_nats::jetstream::consumer::pull::Config {
                    durable_name: Some(durable_name.to_string()),
                    filter_subject: filter_subject.to_string(),
                    ack_policy: async_nats::jetstream::consumer::AckPolicy::Explicit,
                    deliver_policy: async_nats::jetstream::consumer::DeliverPolicy::New,
                    max_deliver: 3,
                    ..Default::default()
                },
            )
            .await
            .map_err(|e| Error::CreateConsumerFailed(e.to_string()))?;

        Ok(Self {
            name: name.to_string(),
            handler,
            consumer,
            ctx: nats.js().clone(),
            stream_name: stream_name.to_string(),
            durable_name: durable_name.to_string(),
        })
    }
}

impl<H: JetStreamMessageHandler> Handler for JsConsumer<H> {
    type Error = Error;
    type Message = NatsMessage<Bytes, JetStream>;

    async fn handle(&mut self, message: Self::Message) -> Result<bool> {
        self.handler.handle(message).await?;
        Ok(false)
    }

    async fn receive(&mut self) -> Result<Option<Self::Message>> {
        let mut messages = self
            .consumer
            .messages()
            .await
            .map_err(|e| Error::FetchMessagesFailed(e.to_string()))?;

        match messages.try_next().await {
            Ok(Some(js_msg)) => {
                let nats_msg = NatsMessage::<Bytes, JetStream>::from_jetstream(
                    self.ctx.clone(),
                    self.stream_name.clone(),
                    self.durable_name.clone(),
                    js_msg,
                )
                .await
                .map_err(|e| Error::HeaderParse(e.to_string()))?;

                Ok(Some(nats_msg))
            }
            Ok(None) => Ok(None),
            Err(e) => {
                error!("Error reading message: {}", e);
                Ok(None)
            }
        }
    }

    fn display_name() -> &'static str {
        "JsConsumer"
    }
}

// ========== CORE CONSUMER ==========
pub struct CoreConsumer<H: CoreMessageHandler> {
    #[allow(unused)]
    name: String,
    handler: H,
    subscriber: async_nats::Subscriber,
}

impl<H: CoreMessageHandler> CoreConsumer<H> {
    pub async fn new(
        name: &str,
        nats: &NatsClient,
        subject: &'static str,
        handler: H,
    ) -> Result<Self> {
        let subscriber = nats.subscribe_raw(subject).await?;

        Ok(Self {
            name: name.to_string(),
            handler,
            subscriber,
        })
    }
}

impl<H: CoreMessageHandler> Handler for CoreConsumer<H> {
    type Error = Error;
    type Message = NatsMessage<Bytes, Core>;

    async fn handle(&mut self, message: Self::Message) -> Result<bool> {
        self.handler.handle(message).await?;
        Ok(false)
    }

    async fn receive(&mut self) -> Result<Option<Self::Message>> {
        match self.subscriber.next().await {
            Some(msg) => {
                // from_core сам распаковывает payload и парсит оба заголовка.
                let nats_msg = NatsMessage::<Bytes, Core>::from_core(msg)
                    .map_err(|e| Error::HeaderParse(e.to_string()))?;
                Ok(Some(nats_msg))
            }
            None => Ok(None),
        }
    }

    fn display_name() -> &'static str {
        "CoreConsumer"
    }
}
