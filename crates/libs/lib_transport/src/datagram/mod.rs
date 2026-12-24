use crate::Result;
use crate::traits::DatagramTransport;
use lib_protocol::Identity;
use lib_utils::time::Duration;
use std::sync::Arc;

pub mod fragmentation;
pub mod header;
pub mod jitter;
pub mod packet;
pub mod receiver;
pub mod sender;
pub mod slot;
pub mod stats;
pub mod types;

#[cfg(feature = "bus")]
pub mod bus;

pub use fragmentation::FragmentAssembler;
pub use header::{DATAGRAM_HEADER_SIZE, DatagramHeader, MAX_PAYLOAD_SIZE};
pub use packet::ReceivedDatagram;
pub use receiver::DatagramReceiver;
pub use sender::DatagramSender;
pub use stats::DatagramStats;
pub use types::{DatagramFlags, DatagramType};

pub struct Datagram<T: DatagramTransport + Clone> {
    pub sender: DatagramSender<T>,
    pub receiver: DatagramReceiver<T>,
}

impl<T: DatagramTransport + Clone> Datagram<T> {
    pub fn receiver_only(transport: T) -> DatagramReceiver<T> {
        let stats = Arc::new(DatagramStats::default());
        DatagramReceiver::new(transport, stats)
    }

    pub fn sender_only(transport: T) -> DatagramSender<T> {
        let stats = Arc::new(DatagramStats::default());
        DatagramSender::new(transport, stats)
    }

    pub fn new(transport: T) -> Self {
        let stats = Arc::new(DatagramStats::default());
        let sender = DatagramSender::new(transport.clone(), stats.clone());
        let receiver = DatagramReceiver::new(transport, stats);

        Self { sender, receiver }
    }

    #[inline(always)]
    pub fn into_split(self) -> (DatagramSender<T>, DatagramReceiver<T>) {
        (self.sender, self.receiver)
    }

    /// Регистрирует исходящий поток `identity` (ключ — полная `Identity`, а не только слот).
    #[inline(always)]
    pub fn with_codec(
        mut self,
        identity: Identity,
        clock_rate: u32,
        packet_interval_ms: u32,
    ) -> Self {
        self.sender
            .add_stream(identity, clock_rate, packet_interval_ms);
        self
    }

    #[inline(always)]
    pub fn with_opus(self, identity: Identity) -> Self {
        self.with_codec(identity, 48_000, 20)
    }

    #[inline(always)]
    pub fn add_stream(&mut self, identity: Identity, clock_rate: u32, packet_interval_ms: u32) {
        self.sender
            .add_stream(identity, clock_rate, packet_interval_ms);
    }

    #[inline(always)]
    pub fn remove_stream(&mut self, identity: Identity) {
        self.sender.remove_stream(identity);
    }

    #[inline(always)]
    pub fn set_stream_enabled(&mut self, identity: Identity, enabled: bool) {
        self.sender.set_stream_enabled(identity, enabled);
    }

    #[inline(always)]
    pub fn reset_stream_timestamp(&mut self, identity: Identity) {
        self.sender.reset_stream_timestamp(identity);
    }

    #[inline(always)]
    pub async fn send(
        &mut self,
        payload: &[u8],
        flags: DatagramFlags,
        typ: DatagramType,
        identity: Identity,
    ) -> Result<u32> {
        self.sender.send(payload, flags, typ, identity).await
    }

    #[inline(always)]
    pub async fn send_opus(&mut self, opus_data: &[u8], identity: Identity) -> Result<u32> {
        self.sender.send_opus(opus_data, identity).await
    }

    /// Голос с явной позицией в медиапотоке: RTP-таймстамп = `base + media_position`.
    #[inline(always)]
    pub async fn send_opus_at(
        &mut self,
        opus_data: &[u8],
        identity: Identity,
        media_position: u64,
    ) -> Result<u32> {
        self.sender
            .send_opus_at(opus_data, identity, media_position)
            .await
    }

    #[inline(always)]
    pub async fn send_opus_keyframe(
        &mut self,
        opus_data: &[u8],
        identity: Identity,
    ) -> Result<u32> {
        self.sender.send_opus_keyframe(opus_data, identity).await
    }

    #[inline(always)]
    pub async fn send_h264(
        &mut self,
        h264_data: &[u8],
        is_keyframe: bool,
        identity: Identity,
    ) -> Result<u32> {
        self.sender
            .send_h264(h264_data, is_keyframe, identity)
            .await
    }

    #[inline(always)]
    pub async fn forward(&mut self, datagram: ReceivedDatagram, identity: Identity) -> Result<u32> {
        self.sender.forward(datagram, identity).await
    }

    #[inline(always)]
    pub async fn send_large(
        &mut self,
        payload: &[u8],
        flags: DatagramFlags,
        typ: DatagramType,
        identity: Identity,
    ) -> Result<u32> {
        self.sender.send_large(payload, flags, typ, identity).await
    }

    #[inline(always)]
    pub fn max_payload_size(&self) -> usize {
        self.sender.max_payload_size()
    }

    #[inline(always)]
    pub async fn receive(&self) -> Option<ReceivedDatagram> {
        self.receiver.receive().await
    }

    #[inline(always)]
    pub async fn receive_timeout(&self, timeout: Duration) -> Option<ReceivedDatagram> {
        self.receiver.receive_timeout(timeout).await
    }

    #[inline(always)]
    pub fn stats(&self) -> Arc<DatagramStats> {
        self.sender.stats()
    }

    #[inline(always)]
    pub fn reset_stats(&self) {
        self.sender.reset_stats();
    }
}

#[cfg(test)]
#[cfg(feature = "server")]
mod tests {
    use lib_protocol::{Slot, Ssrc};
    use lib_utils::time::Duration;
    use std::net::SocketAddr;
    use std::path::Path;
    use std::sync::Once;
    use std::sync::atomic::Ordering;

    use tokio::time;
    use tracing::info;
    use url::Url;

    use crate::quic::transport::QuicTransport;
    use crate::quic::{QuicClient, QuicServer};
    use crate::tls::TlsLoader;

    use super::*;

    const CERT: &str = "./.certs/cert.pem";
    const KEY: &str = "./.certs/key.pem";

    static INIT: Once = Once::new();

    fn init_tests() {
        INIT.call_once(|| {
            TlsLoader::init_provider();
        });
    }

    fn client() -> QuicClient {
        #[cfg(not(target_arch = "wasm32"))]
        {
            return QuicClient::new(Path::new(CERT)).unwrap();
        }

        #[cfg(target_arch = "wasm32")]
        {
            return QuicClient::new().unwrap();
        }
    }

    fn url_for(addr: SocketAddr) -> Url {
        format!("https://127.0.0.1:{}", addr.port())
            .parse()
            .unwrap()
    }

    async fn start_test_server() -> SocketAddr {
        let server = QuicServer::new(
            "127.0.0.1:0".parse().unwrap(),
            Path::new(CERT),
            Path::new(KEY),
        )
        .unwrap();

        let addr = server.local_addr().unwrap();

        tokio::spawn(async move {
            server.run(handle_test_connection, ()).await.unwrap();
        });

        time::sleep(Duration::from_millis(50)).await;
        addr
    }

    /// Сервер принимает датаграммы и эхом возвращает их обратно.
    async fn handle_test_connection(transport: QuicTransport, _state: ()) -> crate::Result<()> {
        info!("Test server: client connected");

        info!(
            "SERVER max_datagram_size = {}",
            transport.session.max_datagram_size()
        );

        // Серверу состояние исходящих потоков не нужно: он только пересылает чужие датаграммы.
        let datagram = Datagram::new(transport);
        let (mut sender, receiver) = datagram.into_split();

        tokio::spawn(async move {
            while let Some(dgram) = receiver.receive().await {
                info!(
                    "Test server received: seq={}, size={}, type={:?}",
                    dgram.sequence,
                    dgram.data.len(),
                    dgram.typ
                );

                // Эхо: отправляем те же данные обратно
                let identity = dgram.identity;
                if let Err(e) = sender.forward(dgram, identity).await {
                    info!("Test server echo failed: {:?}", e);
                    break;
                }
            }
        });

        Ok(())
    }

    /// Базовый round-trip: отправка → приём эха → проверка данных.
    #[tokio::test]
    async fn test_roundtrip() {
        init_tests();
        let server_addr = start_test_server().await;

        let client = client();
        let transport = client.connect(url_for(server_addr)).await.unwrap();

        let identity = Identity(Ssrc(3), Slot(1));
        let mut datagram = Datagram::new(transport).with_opus(identity);

        let payload = b"Hello Voice!";
        datagram.send_opus(payload, identity).await.unwrap();

        let received = datagram
            .receive_timeout(Duration::from_secs(2))
            .await
            .expect("Should receive echo");

        assert_eq!(&received.data, &payload[..], "Echo payload mismatch");
        assert_eq!(received.identity, identity, "Echo identity mismatch");
    }

    /// Множественные пакеты: 5 сообщений туда-обратно.
    #[tokio::test]
    async fn test_multiple_packets_roundtrip() {
        init_tests();
        let server_addr = start_test_server().await;

        let client = client();
        let transport = client.connect(url_for(server_addr)).await.unwrap();

        let identity = Identity(Ssrc(3), Slot(1));
        let mut datagram = Datagram::new(transport).with_opus(identity);

        for i in 0..5 {
            let payload = format!("Packet {}", i);
            datagram
                .send_opus(payload.as_bytes(), identity)
                .await
                .unwrap();

            let received = datagram
                .receive_timeout(Duration::from_secs(2))
                .await
                .expect("Should receive echo");

            assert_eq!(received.data, payload.as_bytes());
        }
    }

    /// Фрагментация: большое сообщение (3000 байт) разбивается и собирается обратно.
    #[tokio::test]
    async fn test_large_roundtrip() {
        init_tests();
        let server_addr = start_test_server().await;

        let client = client();
        let transport = client.connect(url_for(server_addr)).await.unwrap();

        let identity = Identity(Ssrc(3), Slot(1));
        let mut datagram = Datagram::new(transport).with_opus(identity);

        let payload = vec![0xAB; 3000];
        datagram
            .send_large(
                &payload,
                DatagramFlags::empty(),
                DatagramType::Voice,
                identity,
            )
            .await
            .unwrap();

        let mut assembler = FragmentAssembler::new();
        let mut assembled = None;

        while assembled.is_none() {
            let part = datagram
                .receive_timeout(Duration::from_secs(2))
                .await
                .expect("Should receive fragment");

            assembled = assembler.push(part);
        }

        assert_eq!(assembled.unwrap().as_ref(), payload.as_slice());
    }

    /// Таймаут: если сервер не отвечает, receive_timeout возвращает None.
    #[tokio::test]
    async fn test_receive_timeout() {
        init_tests();
        let server_addr = start_test_server().await;

        let client = client();
        let transport = client.connect(url_for(server_addr)).await.unwrap();

        let identity = Identity(Ssrc(3), Slot(1));
        let datagram = Datagram::new(transport).with_opus(identity);

        // Ничего не отправляем — эха быть не должно
        let result = datagram.receive_timeout(Duration::from_millis(200)).await;

        assert!(result.is_none(), "Should timeout without incoming data");
    }

    /// Счётчики статистики: отправлено 2 пакета — счётчик 2.
    #[tokio::test]
    async fn test_stats() {
        init_tests();
        let server_addr = start_test_server().await;

        let client = client();
        let transport = client.connect(url_for(server_addr)).await.unwrap();

        let identity = Identity(Ssrc(3), Slot(1));
        let mut datagram = Datagram::new(transport).with_opus(identity);

        datagram.send_opus(b"normal", identity).await.unwrap();
        datagram
            .send_opus_keyframe(b"keyframe", identity)
            .await
            .unwrap();
        assert_eq!(
            datagram.stats().packets_sent.load(Ordering::Relaxed),
            2,
            "Should have sent 2 packets"
        );

        // Дожидаемся эха, чтобы фоновые задачи не рвались
        time::sleep(Duration::from_millis(200)).await;
    }

    /// Отправка в отключённый слот возвращает ошибку.
    #[tokio::test]
    async fn test_slot_disabled() {
        init_tests();
        let server_addr = start_test_server().await;

        let client = client();
        let transport = client.connect(url_for(server_addr)).await.unwrap();

        let identity = Identity(Ssrc(3), Slot(1));
        let mut datagram = Datagram::new(transport).with_opus(identity);

        datagram.set_stream_enabled(identity, false);
        let result = datagram.send_opus(b"should fail", identity).await;

        assert!(result.is_err(), "Send to disabled slot should fail");
    }
}
