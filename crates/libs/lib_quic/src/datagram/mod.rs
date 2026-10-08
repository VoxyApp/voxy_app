use super::Result;
use lib_protocol::{Identity, Slot, Ssrc};
use quinn::Connection;
use std::sync::Arc;
use std::time::Duration;

pub mod fragmentation;
pub mod header;
pub mod jitter;
pub mod packet;
pub mod receiver;
pub mod sender;
pub mod slot;
pub mod stats;
pub mod types;

pub use fragmentation::FragmentAssembler;
pub use header::{DATAGRAM_HEADER_SIZE, DatagramHeader, MIN_MTU};
pub use packet::ReceivedDatagram;
pub use receiver::DatagramReceiver;
pub use sender::DatagramSender;
pub use stats::DatagramStats;
pub use types::{DatagramFlags, DatagramType};

#[derive(Debug)]
pub struct Datagram {
    pub sender: DatagramSender,
    pub receiver: DatagramReceiver,
}

impl Datagram {
    pub fn receiver_only(connection: Connection) -> DatagramReceiver {
        let stats = Arc::new(DatagramStats::default());
        DatagramReceiver::new(connection, stats)
    }

    pub fn sender_only(connection: Connection) -> DatagramSender {
        let stats = Arc::new(DatagramStats::default());
        DatagramSender::new(connection, stats)
    }

    pub fn new(connection: Connection) -> Self {
        let stats = Arc::new(DatagramStats::default());
        let sender = DatagramSender::new(connection.clone(), stats.clone());
        let receiver = DatagramReceiver::new(connection, stats);

        Self { sender, receiver }
    }

    #[inline(always)]
    pub fn into_split(self) -> (DatagramSender, DatagramReceiver) {
        (self.sender, self.receiver)
    }

    #[inline(always)]
    pub fn with_codec(mut self, slot: Slot, clock_rate: u32, packet_interval_ms: u32) -> Self {
        self.sender.add_slot(slot, clock_rate, packet_interval_ms);
        self
    }

    #[inline(always)]
    pub fn with_opus(self, slot: Slot) -> Self {
        self.with_codec(slot, 48_000, 20)
    }

    #[inline(always)]
    pub fn add_slot(&mut self, slot: Slot, clock_rate: u32, packet_interval_ms: u32) {
        self.sender.add_slot(slot, clock_rate, packet_interval_ms);
    }

    #[inline(always)]
    pub fn remove_slot(&mut self, slot: Slot) {
        self.sender.remove_slot(slot);
    }

    #[inline(always)]
    pub fn set_slot_enabled(&mut self, slot: Slot, enabled: bool) {
        self.sender.set_slot_enabled(slot, enabled);
    }

    #[inline(always)]
    pub fn reset_slot_timestamp(&mut self, slot: Slot) {
        self.sender.reset_slot_timestamp(slot);
    }

    #[inline(always)]
    pub fn send(
        &mut self,
        payload: &[u8],
        flags: DatagramFlags,
        typ: DatagramType,
        identity: Identity,
    ) -> Result<u32> {
        self.sender.send(payload, flags, typ, identity)
    }

    #[inline(always)]
    pub fn send_opus(&mut self, opus_data: &[u8], identity: Identity) -> Result<u32> {
        self.sender.send_opus(opus_data, identity)
    }

    #[inline(always)]
    pub fn send_opus_with_fec(&mut self, opus_data: &[u8], identity: Identity) -> Result<u32> {
        self.sender.send_opus_with_fec(opus_data, identity)
    }

    #[inline(always)]
    pub fn send_opus_keyframe(&mut self, opus_data: &[u8], identity: Identity) -> Result<u32> {
        self.sender.send_opus_keyframe(opus_data, identity)
    }

    #[inline(always)]
    pub fn send_h264(
        &mut self,
        h264_data: &[u8],
        is_keyframe: bool,
        identity: Identity,
    ) -> Result<u32> {
        self.sender.send_h264(h264_data, is_keyframe, identity)
    }

    #[inline(always)]
    pub fn forward(&mut self, datagram: ReceivedDatagram, identity: Identity) -> Result<u32> {
        self.sender.forward(datagram, identity)
    }

    #[inline(always)]
    pub fn send_large(
        &mut self,
        payload: &[u8],
        flags: DatagramFlags,
        typ: DatagramType,
        identity: Identity,
    ) -> Result<u32> {
        self.sender.send_large(payload, flags, typ, identity)
    }

    #[inline(always)]
    pub fn max_payload_size(&self) -> usize {
        self.sender.max_payload_size()
    }

    #[inline(always)]
    pub fn is_supported(&self) -> bool {
        self.sender.is_supported()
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
mod tests {

    use std::net::SocketAddr;
    use std::path::Path;
    use std::sync::Once;
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    use tokio::time;
    use tracing::info;

    use super::*;
    use crate::client::QuicClient;
    use crate::server::QuicServer;
    use crate::tls::TlsLoader;

    static INIT: Once = Once::new();

    fn init_tests() {
        INIT.call_once(|| {
            TlsLoader::init_provider();
        });
    }

    const CERT: &str = "./.certs/cert.pem";
    const KEY: &str = "./.certs/key.pem";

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

    async fn handle_test_connection(
        connection: quinn::Connection,
        _state: (),
    ) -> crate::Result<()> {
        info!(
            "Test server: client connected from {}",
            connection.remote_address()
        );

        let slot = Slot(1);
        let datagram = Datagram::new(connection).with_opus(slot);

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    Some(dgram) = datagram.receive() => {
                        info!("Test server received datagram: seq={}, size={}, type={:?}",
                            dgram.sequence, dgram.data.len(), dgram.typ);
                    }
                    else => break,
                }
            }
        });

        Ok(())
    }

    #[tokio::test]
    async fn test_datagram_basic_send() {
        init_tests();
        let server_addr = start_test_server().await;

        let client = QuicClient::new(Path::new(CERT)).unwrap();
        let conn = client.connect(server_addr, "localhost").await.unwrap();

        let identity = Identity(Ssrc(3), Slot(1));

        let mut datagram = Datagram::new(conn).with_opus(identity.slot());
        let test_data = b"Hello Voice!";

        let result = datagram.send_opus(test_data, identity);
        assert!(result.is_ok(), "Send failed: {:?}", result.err());

        time::sleep(Duration::from_millis(100)).await;

        let stats = datagram.stats();
        assert_eq!(stats.packets_sent.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn test_datagram_into_split() {
        init_tests();
        let server_addr = start_test_server().await;

        let client = QuicClient::new(Path::new(CERT)).unwrap();
        let conn = client.connect(server_addr, "localhost").await.unwrap();

        let identity = Identity(Ssrc(3), Slot(1));

        let datagram = Datagram::new(conn).with_opus(identity.slot());
        let (mut sender, receiver) = datagram.into_split();

        let result = sender.send_opus(b"split voice test", identity);
        assert!(result.is_ok());

        time::sleep(Duration::from_millis(100)).await;
        let stats = receiver.stats();
        assert_eq!(stats.packets_sent.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn test_datagram_multiple_packets() {
        init_tests();
        let identity = Identity(Ssrc(3), Slot(1));
        let server_addr = start_test_server().await;
        let client = QuicClient::new(Path::new(CERT)).unwrap();
        let conn = client.connect(server_addr, "localhost").await.unwrap();

        let mut datagram = Datagram::new(conn).with_opus(identity.slot());

        for i in 0..5 {
            let data = format!("Packet {}", i);
            let result = datagram.send_opus(data.as_bytes(), identity);
            assert!(result.is_ok());
        }

        time::sleep(Duration::from_millis(100)).await;
        let stats = datagram.stats();
        assert_eq!(stats.packets_sent.load(Ordering::Relaxed), 5);
    }

    #[tokio::test]
    async fn test_datagram_with_flags() {
        init_tests();
        let identity = Identity(Ssrc(3), Slot(1));
        let server_addr = start_test_server().await;
        let client = QuicClient::new(Path::new(CERT)).unwrap();
        let conn = client.connect(server_addr, "localhost").await.unwrap();

        let mut datagram = Datagram::new(conn).with_opus(identity.slot());

        let result1 = datagram.send_opus(b"normal", identity);
        let result2 = datagram.send_opus_keyframe(b"keyframe", identity);
        let result3 = datagram.send_opus_with_fec(b"with fec", identity);

        assert!(result1.is_ok());
        assert!(result2.is_ok());
        assert!(result3.is_ok());

        time::sleep(Duration::from_millis(100)).await;
        let stats = datagram.stats();
        assert_eq!(stats.packets_sent.load(Ordering::Relaxed), 3);
    }

    #[tokio::test]
    async fn test_datagram_large_packets_send() {
        init_tests();
        let identity = Identity(Ssrc(3), Slot(1));
        let server_addr = start_test_server().await;
        let client = QuicClient::new(Path::new(CERT)).unwrap();
        let conn = client.connect(server_addr, "localhost").await.unwrap();

        let mut datagram = Datagram::new(conn).with_opus(identity.slot());
        let large_data = vec![0xAB; 3000];

        let result = datagram.send_large(
            &large_data,
            DatagramFlags::empty(),
            DatagramType::Voice,
            identity,
        );

        assert!(result.is_ok());

        time::sleep(Duration::from_millis(500)).await;
        let stats = datagram.stats();
        let packets_sent = stats.packets_sent.load(Ordering::Relaxed);
        assert_eq!(packets_sent, 3, "Should have sent 3 fragments");
    }
}
