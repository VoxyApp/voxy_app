use async_nats::{
    jetstream::{self, context::GetStreamByNameErrorKind},
    Client as NatsClientCore,
};
use bytes::Bytes;
use futures::StreamExt;
use std::time::Duration;
use tracing::{debug, error};

use lib_protocol::{Encoder, ServiceType};

use crate::{
    consumer::{CoreConsumer, CoreMessageHandler, JetStreamMessageHandler, JsConsumer},
    message::{Core, MessageState, NatsMessage, NatsMessageType},
    Error, Result,
};

/// Высокоуровневый клиент для работы с NATS через NatsMessage
pub struct NatsClient {
    nats: NatsClientCore,
    js: jetstream::Context,
    encoder: Encoder,
}

impl Clone for NatsClient {
    fn clone(&self) -> Self {
        Self {
            nats: self.nats.clone(),
            js: self.js.clone(),
            encoder: Encoder::new(),
        }
    }
}

impl NatsClient {
    /// Создать нового клиента
    pub fn new(nats: NatsClientCore, js: jetstream::Context) -> Self {
        Self {
            nats,
            js,
            encoder: Encoder::new(),
        }
    }

    /// Получить доступ к JetStream
    pub fn js(&self) -> &jetstream::Context {
        &self.js
    }

    // Консумеры

    pub async fn create_core_consumer<H: CoreMessageHandler>(
        &self,
        name: &str,
        subject: &'static str,
        handler: H,
    ) -> Result<CoreConsumer<H>> {
        CoreConsumer::new(name, self, subject, handler).await
    }

    pub async fn create_js_consumer<H: JetStreamMessageHandler>(
        &self,
        name: &str,
        stream_name: &str,
        filter_subject: &'static str,
        durable_name: &str,
        handler: H,
    ) -> Result<JsConsumer<H>> {
        JsConsumer::new(
            name,
            self.clone(),
            stream_name,
            filter_subject,
            durable_name,
            handler,
        )
        .await
    }

    // ==================== ПУБЛИКАЦИЯ ====================

    /// Отправить NatsMessage в Core NATS
    pub async fn send(&mut self, msg: &NatsMessage<Core>) -> Result<()> {
        let topic = Self::topic_for(msg);

        debug!("publishng core message to {topic}");

        let data = self.encoder.encode_to_bytes(msg)?;

        self.nats
            .publish(topic, data)
            .await
            .map_err(|e| Error::PublishFailed(e.to_string()))?;
        Ok(())
    }

    /// Отправить NatsMessage в JetStream (с сохранением)
    pub async fn send_js(&mut self, msg: &NatsMessage<Core>) -> Result<()> {
        let topic = Self::js_topic_for(msg);

        debug!("publishng js message to {topic}");

        let data = self.encoder.encode_to_bytes(msg)?;

        let ack = self
            .js
            .publish(topic, data)
            .await
            .map_err(|e| Error::JetStreamPublishFailed(e.to_string()))?;

        ack.await
            .map_err(|e| Error::JetStreamAckFailed(e.to_string()))?;
        Ok(())
    }

    /// Определить топик для NatsMessage
    const fn topic_for<S: MessageState>(msg: &NatsMessage<S>) -> &'static str {
        match msg.msg_type {
            NatsMessageType::Command => msg.target.command_topic(),
            NatsMessageType::Event => msg.target.event_topic(),
            _ => msg.target.command_topic(),
        }
    }

    /// Определить топик для js NatsMessage
    const fn js_topic_for<S: MessageState>(msg: &NatsMessage<S>) -> &'static str {
        // Только команды отправляем в JetStream
        match msg.msg_type {
            NatsMessageType::Command => msg.target.js_command_topic(),
            NatsMessageType::Event => msg.target.js_event_topic(),
            _ => msg.target.js_command_topic(),
        }
    }

    // ==================== ПОДПИСКИ ====================

    /// Подписка на все сообщения сервиса (команды + события)
    pub async fn subscribe_to_service(
        &self,
        service: ServiceType,
    ) -> Result<async_nats::Subscriber> {
        self.nats
            .subscribe(service.all_topics_pattern())
            .await
            .map_err(|e| Error::SubscribeFailed(e.to_string()))
    }

    /// Подписка только на команды сервиса
    pub async fn subscribe_to_commands(
        &self,
        service: ServiceType,
    ) -> Result<async_nats::Subscriber> {
        self.nats
            .subscribe(service.command_topic())
            .await
            .map_err(|e| Error::SubscribeFailed(e.to_string()))
    }

    /// Подписка только на события сервиса
    pub async fn subscribe_to_events(
        &self,
        service: ServiceType,
    ) -> Result<async_nats::Subscriber> {
        self.nats
            .subscribe(service.event_topic())
            .await
            .map_err(|e| Error::SubscribeFailed(e.to_string()))
    }

    /// Подписка на конкретный топик (сырая)
    pub async fn subscribe_raw(&self, topic: &'static str) -> Result<async_nats::Subscriber> {
        self.nats
            .subscribe(topic)
            .await
            .map_err(|e| Error::SubscribeFailed(e.to_string()))
    }

    // ==================== УПРАВЛЕНИЕ STREAM ====================

    pub async fn delete_stream(&self, name: &str) -> Result<()> {
        match self.js.delete_stream(name).await {
            Ok(_) => Ok(()),
            Err(e) => {
                error!("Delete stream failed: {e}");
                Err(Error::DeleteStream)
            }
        }
    }

    /// Получить или создать stream
    pub async fn get_or_create_stream(
        &self,
        name: &str,
        subjects: Vec<String>,
        max_age: Duration,
    ) -> Result<jetstream::stream::Stream> {
        match self.js.get_stream(name).await {
            Ok(stream) => Ok(stream),
            Err(e) => {
                if e.to_string().contains("not found") {
                    self.js
                        .create_stream(jetstream::stream::Config {
                            name: name.to_string(),
                            subjects,
                            storage: jetstream::stream::StorageType::File,
                            max_age,
                            ..Default::default()
                        })
                        .await
                        .map_err(|e| Error::CreateStreamFailed(e.to_string()))
                } else {
                    Err(Error::GetStreamFailed(e.to_string()))
                }
            }
        }
    }

    /// Создать consumer для чтения истории
    pub async fn create_history_consumer(
        &self,
        stream_name: &str,
        filter_subject: &str,
    ) -> Result<jetstream::consumer::PullConsumer> {
        let stream = self
            .js
            .get_stream(stream_name)
            .await
            .map_err(|e| Error::GetStreamFailed(e.to_string()))?;

        stream
            .create_consumer(jetstream::consumer::pull::Config {
                filter_subject: filter_subject.to_string(),
                ack_policy: jetstream::consumer::AckPolicy::Explicit,
                deliver_policy: jetstream::consumer::DeliverPolicy::All,
                ..Default::default()
            })
            .await
            .map_err(|e| Error::CreateConsumerFailed(e.to_string()))
    }

    /// Прочитать историю сообщений
    pub async fn fetch_history<F, Fut>(
        &self,
        stream_name: &str,
        filter_subject: &str,
        max_messages: usize,
        mut handler: F,
    ) -> Result<()>
    where
        F: FnMut(jetstream::Message) -> Fut,
        Fut: std::future::Future<Output = Result<()>>,
    {
        let consumer = self
            .create_history_consumer(stream_name, filter_subject)
            .await?;

        let mut messages = consumer
            .fetch()
            .max_messages(max_messages)
            .messages()
            .await
            .map_err(|e| Error::FetchMessagesFailed(e.to_string()))?;

        while let Some(msg_result) = messages.next().await {
            let msg = msg_result.map_err(|e| Error::ReceiveMessageFailed(e.to_string()))?;
            handler(msg).await?;
        }

        Ok(())
    }
}
