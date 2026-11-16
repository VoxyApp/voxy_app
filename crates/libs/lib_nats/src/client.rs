use async_nats::{
    Client as NatsClientCore,
    jetstream::{self},
};
use bytes::Bytes;
use futures::StreamExt;
use lib_protocol::Encoder;
use lib_utils::time::Duration;
use tracing::{debug, error};

use crate::{
    Error, Result,
    consumer::{CoreConsumer, CoreMessageHandler, JetStreamMessageHandler, JsConsumer},
    message::{Core, JetStream, MessageState, NatsMessage},
    topic::ServiceTopics,
};

/// Generic-расширение клиента: привязывает маркер топиков `K` к набору
/// методов, убирая turbofish с мест вызова.
///
/// Верхний слой (сервисные расширения типа `ChatExt`) строится на этом
/// трейте через blanket impl — поэтому его можно реализовать для любого
/// типа, включая моки в тестах.
pub trait TopicsExt<K: ServiceTopics> {
    /// Отправка через Core NATS (at-most-once).
    async fn send_via<S: MessageState>(&mut self, msg: &NatsMessage<Bytes, S>) -> Result<()>;

    /// Отправка через JetStream (попадает в стрим, переживает рестарт консюмера).
    async fn send_js_via<S: MessageState>(&mut self, msg: &NatsMessage<Bytes, S>) -> Result<()>;
}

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

    /// Создать core-консумер, подписанный на команды сервиса `K`
    pub async fn create_command_consumer_for<K: ServiceTopics, H: CoreMessageHandler>(
        &self,
        name: &str,
        handler: H,
    ) -> Result<CoreConsumer<H>> {
        self.create_core_consumer(name, K::COMMAND, handler).await
    }

    /// Создать core-консумер, подписанный на все топики сервиса `K`
    pub async fn create_service_consumer_for<K: ServiceTopics, H: CoreMessageHandler>(
        &self,
        name: &str,
        handler: H,
    ) -> Result<CoreConsumer<H>> {
        self.create_core_consumer(name, K::ALL, handler).await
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

    /// Создать JS-консумер, читающий команды сервиса `K` из потока `stream_name`
    pub async fn create_js_consumer_for<K: ServiceTopics, H: JetStreamMessageHandler>(
        &self,
        name: &str,
        stream_name: &str,
        durable_name: &str,
        handler: H,
    ) -> Result<JsConsumer<H>> {
        self.create_js_consumer(name, stream_name, K::JS_COMMAND, durable_name, handler)
            .await
    }

    // ==================== ПУБЛИКАЦИЯ ====================

    /// Отправить NatsMessage в Core NATS.
    ///
    /// `K` — маркер топиков сервиса-получателя. Соответствие
    /// `msg.target` и `K::KIND` проверяется в debug-сборках.
    pub async fn send<K: ServiceTopics, T>(&mut self, msg: &NatsMessage<T, Core>) -> Result<()> {
        debug_assert_eq!(
            msg.target,
            K::KIND,
            "topic marker mismatch: message targets {:?}, but K describes {:?}",
            msg.target,
            K::KIND
        );

        let topic = K::topic_for(msg.msg_type);

        debug!("publishing core message to {topic}");

        let data = self.encoder.encode_to_bytes(msg)?;

        self.nats
            .publish(topic, data)
            .await
            .map_err(|e| Error::PublishFailed(e.to_string()))?;
        Ok(())
    }

    /// Отправить NatsMessage в JetStream (с сохранением)
    pub async fn send_js<K: ServiceTopics, T>(
        &mut self,
        msg: &NatsMessage<T, JetStream>,
    ) -> Result<()> {
        debug_assert_eq!(
            msg.target,
            K::KIND,
            "topic marker mismatch: message targets {:?}, but K describes {:?}",
            msg.target,
            K::KIND
        );

        let topic = K::js_topic_for(msg.msg_type);

        debug!("publishing js message to {topic}");

        let data = self.encoder.encode_to_bytes(msg)?;

        self.nats
            .publish(topic, data)
            .await
            .map_err(|e| Error::PublishFailed(e.to_string()))?;
        Ok(())
    }

    // ==================== ПОДПИСКИ ====================

    /// Подписка на все сообщения сервиса `K` (команды + события)
    pub async fn subscribe_to_service<K: ServiceTopics>(&self) -> Result<async_nats::Subscriber> {
        self.nats
            .subscribe(K::ALL)
            .await
            .map_err(|e| Error::SubscribeFailed(e.to_string()))
    }

    /// Подписка только на команды сервиса `K`
    pub async fn subscribe_to_commands<K: ServiceTopics>(&self) -> Result<async_nats::Subscriber> {
        self.nats
            .subscribe(K::COMMAND)
            .await
            .map_err(|e| Error::SubscribeFailed(e.to_string()))
    }

    /// Подписка только на события сервиса `K`
    pub async fn subscribe_to_events<K: ServiceTopics>(&self) -> Result<async_nats::Subscriber> {
        self.nats
            .subscribe(K::EVENT)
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

    /// Получить или создать stream для сервиса `K`
    /// (subjects — все core-топики сервиса)
    pub async fn get_or_create_stream_for<K: ServiceTopics>(
        &self,
        name: &str,
        max_age: Duration,
    ) -> Result<jetstream::stream::Stream> {
        let subjects = vec![K::COMMAND.to_string(), K::EVENT.to_string()];
        self.get_or_create_stream(name, subjects, max_age).await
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

    /// Создать consumer для чтения истории команд сервиса `K`
    pub async fn create_history_consumer_for<K: ServiceTopics>(
        &self,
        stream_name: &str,
    ) -> Result<jetstream::consumer::PullConsumer> {
        self.create_history_consumer(stream_name, K::COMMAND).await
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

    /// Прочитать историю команд сервиса `K`
    pub async fn fetch_history_for<K: ServiceTopics, F, Fut>(
        &self,
        stream_name: &str,
        max_messages: usize,
        handler: F,
    ) -> Result<()>
    where
        F: FnMut(jetstream::Message) -> Fut,
        Fut: std::future::Future<Output = Result<()>>,
    {
        self.fetch_history(stream_name, K::COMMAND, max_messages, handler)
            .await
    }
}
