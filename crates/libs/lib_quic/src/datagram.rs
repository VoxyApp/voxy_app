use crate::Ssrc;

use super::{Error, Result};
use bytes::{Bytes, BytesMut};
use quinn::Connection;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tracing::{debug, warn};

// TODO: Добавить разделение на Reader/Writer
#[repr(transparent)]
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq, Hash)]
pub struct Slot(u16);

impl Slot {
    pub const fn new(id: u16) -> Self {
        Self(id)
    }

    pub const fn as_u16(&self) -> u16 {
        self.0
    }

    pub const fn to_le_bytes(&self) -> [u8; 2] {
        self.0.to_le_bytes()
    }

    pub const fn from_le_bytes(bytes: [u8; 2]) -> Self {
        Self(u16::from_le_bytes(bytes))
    }
}

impl From<u16> for Slot {
    fn from(id: u16) -> Self {
        Self(id)
    }
}

impl From<Slot> for u16 {
    fn from(slot: Slot) -> Self {
        slot.0
    }
}

impl std::fmt::Display for Slot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

// Константы для флагов и минимальных размеров
const DATAGRAM_HEADER_SIZE: usize = 16;
const MIN_MTU: usize = 1200;
const FRAGMENT_FLAG: u8 = 0x80;
const FEC_FLAG: u8 = 0x40;
const KEYFRAME_FLAG: u8 = 0x01;
const LAST_FRAGMENT_FLAG: u8 = 0x20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DatagramType {
    Voice = 0x01,
    Video = 0x02,
    Heartbeat = 0x03,
    Command = 0x04,
    Custom(u8),
}

impl DatagramType {
    pub const fn header_size() -> usize {
        DATAGRAM_HEADER_SIZE
    }

    pub const fn as_byte(&self) -> u8 {
        match self {
            DatagramType::Voice => 0x01,
            DatagramType::Video => 0x02,
            DatagramType::Heartbeat => 0x03,
            DatagramType::Command => 0x04,
            DatagramType::Custom(b) => *b,
        }
    }

    pub const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0x01 => Some(DatagramType::Voice),
            0x02 => Some(DatagramType::Video),
            0x03 => Some(DatagramType::Heartbeat),
            0x04 => Some(DatagramType::Command),
            b => Some(DatagramType::Custom(b)),
        }
    }

    pub const fn priority(&self) -> u8 {
        match self {
            DatagramType::Command => 20,  // Высокий приоритет
            DatagramType::Voice => 10,    // Высокий приоритет
            DatagramType::Video => 5,     // Средний
            DatagramType::Heartbeat => 1, // Низкий
            _ => 0,
        }
    }
}

// Заголовок датаграммы (16 байт)
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DatagramHeader {
    typ: u8,
    flags: u8,
    ssrc: Ssrc,
    slot: Slot,
    sequence: u32,
    timestamp: u32,
}

impl DatagramHeader {
    #[allow(unused)]
    pub const fn size() -> usize {
        DATAGRAM_HEADER_SIZE
    }

    #[inline(always)]
    const fn new(
        typ: DatagramType,
        sequence: u32,
        ssrc: Ssrc,
        slot: Slot,
        flags: u8,
        timestamp: u32,
    ) -> Self {
        Self {
            typ: typ.as_byte(),
            flags,
            ssrc,
            sequence,
            timestamp,
            slot,
        }
    }

    const fn to_bytes(&self) -> [u8; DATAGRAM_HEADER_SIZE] {
        let mut bytes = [0u8; DATAGRAM_HEADER_SIZE];
        bytes[0] = self.typ;
        bytes[1] = self.flags;

        // SSRC (4 байта)
        bytes[2] = (self.ssrc.0 & 0xFF) as u8;
        bytes[3] = ((self.ssrc.0 >> 8) & 0xFF) as u8;
        bytes[4] = ((self.ssrc.0 >> 16) & 0xFF) as u8;
        bytes[5] = ((self.ssrc.0 >> 24) & 0xFF) as u8;

        // Slot (2 байта)
        bytes[6] = (self.slot.0 & 0xFF) as u8;
        bytes[7] = ((self.slot.0 >> 8) & 0xFF) as u8;

        // Sequence (4 байта)
        bytes[8] = (self.sequence & 0xFF) as u8;
        bytes[9] = ((self.sequence >> 8) & 0xFF) as u8;
        bytes[10] = ((self.sequence >> 16) & 0xFF) as u8;
        bytes[11] = ((self.sequence >> 24) & 0xFF) as u8;

        // Timestamp (4 байта)
        bytes[12] = (self.timestamp & 0xFF) as u8;
        bytes[13] = ((self.timestamp >> 8) & 0xFF) as u8;
        bytes[14] = ((self.timestamp >> 16) & 0xFF) as u8;
        bytes[15] = ((self.timestamp >> 24) & 0xFF) as u8;

        bytes
    }

    const fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < DATAGRAM_HEADER_SIZE {
            return Err(Error::InvalidDatagramHeader);
        }

        Ok(Self {
            typ: bytes[0],
            flags: bytes[1],
            ssrc: Ssrc::from_le_bytes([bytes[2], bytes[3], bytes[4], bytes[5]]),
            slot: Slot::from_le_bytes([bytes[6], bytes[7]]),
            sequence: u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]),
            timestamp: u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]),
        })
    }
}

#[derive(Default, Debug)]
pub struct DatagramStats {
    pub packets_sent: AtomicU64,
    pub packets_received: AtomicU64,
    pub bytes_sent: AtomicU64,
    pub bytes_received: AtomicU64,
    pub send_errors: AtomicU64,
    pub recv_errors: AtomicU64,
}

#[derive(Debug, Clone)]
struct SlotState {
    seq: u32,
    rtp_timestamp: u32,
    clock_rate: u32,
    packet_interval_ms: u32,
    enabled: bool,
}

impl SlotState {
    fn new(clock_rate: u32, packet_interval_ms: u32) -> Self {
        Self {
            seq: rand::random::<u32>(),
            rtp_timestamp: rand::random::<u32>(),
            clock_rate,
            packet_interval_ms,
            enabled: true,
        }
    }

    const fn next_sequence(&mut self) -> u32 {
        let seq = self.seq;
        self.seq = self.seq.wrapping_add(1);
        seq
    }

    const fn next_timestamp(&mut self) -> u32 {
        let samples_per_packet = (self.clock_rate * self.packet_interval_ms) / 1000;
        let ts = self.rtp_timestamp;
        self.rtp_timestamp = self.rtp_timestamp.wrapping_add(samples_per_packet);
        ts
    }
}

#[derive(Debug)]
pub struct Datagram {
    connection: Connection,
    buf: BytesMut,
    stats: Arc<DatagramStats>,
    max_payload: usize,

    slots: HashMap<u16, SlotState>,
}

impl Datagram {
    // ===== SLOT MANAGEMENT =====

    /// Добавляет новый слот
    pub fn add_slot(&mut self, slot: Slot, clock_rate: u32, packet_interval_ms: u32) {
        self.slots.insert(
            slot.as_u16(),
            SlotState::new(clock_rate, packet_interval_ms),
        );
    }

    /// Удаляет слот
    pub fn remove_slot(&mut self, slot: Slot) {
        self.slots.remove(&slot.as_u16());
    }

    /// Включает/выключает слот
    pub fn set_slot_enabled(&mut self, slot: Slot, enabled: bool) {
        if let Some(state) = self.slots.get_mut(&slot.as_u16()) {
            state.enabled = enabled;
        }
    }

    /// Получает состояние слота (создаёт если нет)
    fn get_slot_state(&mut self, slot: Slot) -> Option<&mut SlotState> {
        self.slots.get_mut(&slot.as_u16())
    }

    /// Сброс timestamp для слота
    pub fn reset_slot_timestamp(&mut self, slot: Slot) {
        if let Some(state) = self.slots.get_mut(&slot.as_u16()) {
            state.rtp_timestamp = rand::random::<u32>();
        }
    }

    pub fn new(connection: Connection) -> Self {
        let max_payload = connection
            .max_datagram_size()
            .unwrap_or(MIN_MTU)
            .saturating_sub(DATAGRAM_HEADER_SIZE);

        Self {
            connection,
            buf: BytesMut::with_capacity(MIN_MTU),
            stats: Arc::new(DatagramStats::default()),
            max_payload,
            slots: HashMap::new(),
        }
    }

    #[inline(always)]
    pub fn with_codec(mut self, slot: Slot, clock_rate: u32, packet_interval_ms: u32) -> Self {
        self.add_slot(slot, clock_rate, packet_interval_ms);
        self
    }

    #[inline(always)]
    pub fn with_opus(self, slot: Slot) -> Self {
        self.with_codec(slot, 48_000, 20)
    }

    /// Возвращает размер заголовка (константа)
    #[inline(always)]
    pub const fn header_size() -> usize {
        DATAGRAM_HEADER_SIZE
    }

    /// Возвращает максимальный размер полезной нагрузки для текущего соединения
    #[inline(always)]
    pub const fn max_payload_size(&self) -> usize {
        self.max_payload
    }

    /// Возвращает максимальный полный размер датаграммы (заголовок + полезная нагрузка)
    #[inline(always)]
    pub const fn max_total_size(&self) -> usize {
        self.max_payload_size() + DATAGRAM_HEADER_SIZE
    }

    /// Проверяет, поддерживаются ли датаграммы соединением
    #[inline(always)]
    pub fn is_supported(&self) -> bool {
        self.connection.max_datagram_size().is_some()
    }

    /// Внутренний метод для подготовки пакета в буфере
    #[inline(always)]
    fn prepare_packet(
        &mut self,
        payload: &[u8],
        flags: u8,
        sequence: u32,
        typ: DatagramType,
        ssrc: Ssrc,
        slot: Slot,
        timestamp: u32,
    ) -> Bytes {
        let header = DatagramHeader::new(typ, sequence, ssrc, slot, flags, timestamp);

        let total_size = DATAGRAM_HEADER_SIZE + payload.len();

        self.buf.reserve(total_size);
        self.buf.extend_from_slice(&header.to_bytes());
        self.buf.extend_from_slice(payload);

        self.buf.split().freeze()
    }

    /// Внутренний метод для отправки подготовленного пакета и обновления статистики
    #[inline(always)]
    fn send_packet(&self, packet: Bytes, payload_len: usize) -> Result<()> {
        match self.connection.send_datagram(packet) {
            Ok(()) => {
                self.stats.packets_sent.fetch_add(1, Ordering::Relaxed);
                self.stats.bytes_sent.fetch_add(
                    (DATAGRAM_HEADER_SIZE + payload_len) as u64,
                    Ordering::Relaxed,
                );
                Ok(())
            }
            Err(e) => {
                self.stats.send_errors.fetch_add(1, Ordering::Relaxed);
                Err(e.into())
            }
        }
    }

    /// Пересылает полученную датаграмму с измененным identity
    /// Сохраняет оригинальные sequence, timestamp, flags
    pub fn forward(
        &mut self,
        datagram: ReceivedDatagram,
        new_ssrc: Ssrc,
        new_slot: Slot,
    ) -> Result<u32> {
        let data_len = datagram.data.len();

        if data_len > self.max_payload {
            return Err(Error::DatagramTooLarge {
                size: data_len,
                max: self.max_payload,
                header_size: DATAGRAM_HEADER_SIZE,
                total_max: self.max_payload + DATAGRAM_HEADER_SIZE,
            });
        }

        let seq = datagram.sequence;
        let header = DatagramHeader {
            typ: datagram.typ.as_byte(),
            flags: datagram.flags,
            timestamp: datagram.timestamp,
            sequence: seq,
            ssrc: new_ssrc,
            slot: new_slot,
        };

        let total_size = DATAGRAM_HEADER_SIZE + data_len;

        self.buf.reserve(total_size);
        self.buf.extend_from_slice(&header.to_bytes());
        self.buf.extend_from_slice(&datagram.data);

        let packet = self.buf.split().freeze();

        self.send_packet(packet, data_len).map(|_| seq)
    }

    /// Отправляет датаграмму
    pub fn send(
        &mut self,
        payload: &[u8],
        flags: u8,
        typ: DatagramType,
        ssrc: Ssrc,
        slot: Slot,
    ) -> Result<u32> {
        if payload.len() > self.max_payload {
            return Err(Error::DatagramTooLarge {
                size: payload.len(),
                max: self.max_payload,
                header_size: DATAGRAM_HEADER_SIZE,
                total_max: self.max_payload + DATAGRAM_HEADER_SIZE,
            });
        }

        let state = self
            .get_slot_state(slot)
            .ok_or(Error::SlotNotFound(slot.as_u16()))?;

        if !state.enabled {
            return Err(Error::SlotDisabled(slot.as_u16()));
        }

        let seq = state.next_sequence();
        let timestamp = state.next_timestamp();

        let packet = self.prepare_packet(payload, flags, seq, typ, ssrc, slot, timestamp);

        self.send_packet(packet, payload.len()).map(|_| seq)
    }

    /// Отправляет большие данные с фрагментацией
    pub fn send_large(
        &mut self,
        payload: &[u8],
        flags: u8,
        typ: DatagramType,
        ssrc: Ssrc,
        slot: Slot,
    ) -> Result<u32> {
        if payload.len() <= self.max_payload {
            return self.send(payload, flags, typ, ssrc, slot);
        }

        let max_payload = self.max_payload;

        let state = self
            .get_slot_state(slot)
            .ok_or(Error::SlotNotFound(slot.as_u16()))?;

        if !state.enabled {
            return Err(Error::SlotDisabled(slot.as_u16()));
        }

        let total_chunks = (payload.len() + max_payload - 1) / max_payload;
        let first_seq = state.seq;
        state.seq = state.seq.wrapping_add(total_chunks as u32);

        let timestamp = state.next_timestamp();

        for (i, chunk) in payload.chunks(max_payload).enumerate() {
            let seq = first_seq.wrapping_add(i as u32);
            let mut frag_flags = flags | FRAGMENT_FLAG;

            if i == total_chunks - 1 {
                frag_flags |= LAST_FRAGMENT_FLAG;
            }

            let packet = self.prepare_packet(chunk, frag_flags, seq, typ, ssrc, slot, timestamp);
            self.send_packet(packet, chunk.len())?;
        }

        Ok(first_seq)
    }

    /// Получает датаграмму
    pub async fn receive(&self) -> Option<ReceivedDatagram> {
        match self.connection.read_datagram().await {
            Ok(raw) => {
                if raw.len() < DATAGRAM_HEADER_SIZE {
                    warn!("Received malformed datagram: too short");
                    self.stats.recv_errors.fetch_add(1, Ordering::Relaxed);
                    return None;
                }

                self.stats.packets_received.fetch_add(1, Ordering::Relaxed);
                self.stats
                    .bytes_received
                    .fetch_add(raw.len() as u64, Ordering::Relaxed);

                let header = match DatagramHeader::from_bytes(&raw[0..DATAGRAM_HEADER_SIZE]) {
                    Ok(h) => h,
                    Err(_) => return None,
                };

                if let Some(typ) = DatagramType::from_byte(header.typ) {
                    return Some(ReceivedDatagram {
                        typ,
                        ssrc: header.ssrc,
                        slot: header.slot,
                        sequence: header.sequence,
                        flags: header.flags,
                        timestamp: header.timestamp,
                        data: raw.slice(DATAGRAM_HEADER_SIZE..),
                        raw,
                    });
                } else {
                    debug!("Ignoring datagram with unknown type: {}", header.typ);
                }

                None
            }
            Err(e) => {
                debug!("Failed to receive datagram: {}", e);
                self.stats.recv_errors.fetch_add(1, Ordering::Relaxed);
                None
            }
        }
    }

    /// Получает датаграмму с таймаутом
    #[inline(always)]
    pub async fn receive_timeout(&self, timeout: std::time::Duration) -> Option<ReceivedDatagram> {
        tokio::time::timeout(timeout, self.receive()).await.ok()?
    }

    /// Возвращает статистику
    #[inline(always)]
    pub fn stats(&self) -> Arc<DatagramStats> {
        self.stats.clone()
    }

    /// Сбрасывает статистику
    pub fn reset_stats(&self) {
        self.stats.packets_sent.store(0, Ordering::Relaxed);
        self.stats.packets_received.store(0, Ordering::Relaxed);
        self.stats.bytes_sent.store(0, Ordering::Relaxed);
        self.stats.bytes_received.store(0, Ordering::Relaxed);
        self.stats.send_errors.store(0, Ordering::Relaxed);
        self.stats.recv_errors.store(0, Ordering::Relaxed);
    }
}

#[derive(Debug, Clone)]
pub struct ReceivedDatagram {
    pub typ: DatagramType,
    pub ssrc: Ssrc,
    pub slot: Slot,
    pub sequence: u32,
    pub flags: u8,
    pub timestamp: u32,
    pub data: Bytes,
    pub raw: Bytes,
}

pub struct FragmentAssembler {
    fragments: BTreeMap<u32, Vec<Bytes>>,
}

impl FragmentAssembler {
    pub fn new() -> Self {
        Self {
            fragments: BTreeMap::new(),
        }
    }

    pub fn push_fragment(&mut self, seq: u32, fragment: Bytes, is_last: bool) -> Option<Bytes> {
        let fragments = self.fragments.entry(seq).or_insert_with(Vec::new);
        fragments.push(fragment);

        if is_last {
            let mut full = BytesMut::new();
            let fragments = self.fragments.remove(&seq).unwrap();

            // Предварительно рассчитываем размер
            let total_size: usize = fragments.iter().map(|b| b.len()).sum();
            full.reserve(total_size);

            for frag in fragments {
                full.extend_from_slice(&frag);
            }
            Some(full.freeze())
        } else {
            None
        }
    }
}

impl Datagram {
    // Простая отправка Opus
    #[inline(always)]
    pub fn send_opus(&mut self, opus_data: &[u8], ssrc: Ssrc, slot: Slot) -> Result<u32> {
        self.send(opus_data, 0, DatagramType::Voice, ssrc, slot)
    }

    // Opus с FEC
    pub fn send_opus_with_fec(&mut self, opus_data: &[u8], ssrc: Ssrc, slot: Slot) -> Result<u32> {
        let fec = Self::calculate_fec(opus_data);
        let mut data_with_fec = BytesMut::with_capacity(opus_data.len() + 4);
        data_with_fec.extend_from_slice(opus_data);
        data_with_fec.extend_from_slice(&fec);
        self.send(&data_with_fec, FEC_FLAG, DatagramType::Voice, ssrc, slot)
    }

    // Opus ключевой кадр
    #[inline(always)]
    pub fn send_opus_keyframe(&mut self, opus_data: &[u8], ssrc: Ssrc, slot: Slot) -> Result<u32> {
        self.send(opus_data, KEYFRAME_FLAG, DatagramType::Voice, ssrc, slot)
    }

    // Простой FEC (XOR от всего пакета)
    fn calculate_fec(data: &[u8]) -> [u8; 4] {
        let mut fec = 0u32;
        for chunk in data.chunks(4) {
            if chunk.len() == 4 {
                fec ^= u32::from_le_bytes(chunk.try_into().unwrap());
            } else {
                let mut bytes = [0u8; 4];
                bytes[..chunk.len()].copy_from_slice(chunk);
                fec ^= u32::from_le_bytes(bytes);
            }
        }
        fec.to_le_bytes()
    }
}

impl Datagram {
    #[inline(always)]
    pub fn send_h264(
        &mut self,
        h264_data: &[u8],
        is_keyframe: bool,
        ssrc: Ssrc,
        slot: Slot,
    ) -> Result<u32> {
        let flags = if is_keyframe { KEYFRAME_FLAG } else { 0 };
        self.send(h264_data, flags, DatagramType::Video, ssrc, slot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::QuicClient;
    use crate::server::QuicServer;
    use crate::tls::TlsLoader;
    use bytes::Bytes;
    use std::net::SocketAddr;
    use std::path::Path;
    use std::sync::Once;
    use std::time::Duration;
    use tokio::time;
    use tracing::info;

    static INIT: Once = Once::new();

    fn init_tests() {
        INIT.call_once(|| {
            TlsLoader::init_provider();
        });
    }

    #[tokio::test]
    async fn test_datagram_basic_send() {
        init_tests();
        let server_addr = start_test_server().await;

        let client = QuicClient::new(Path::new(".certs/cert.pem")).await.unwrap();
        let conn = client.connect(server_addr, "localhost").await.unwrap();

        let ssrc = Ssrc(3);
        let slot = Slot::new(1);

        let mut datagram = Datagram::new(conn).with_opus(slot);
        let test_data = b"Hello Voice!";

        let result = datagram.send_opus(test_data, ssrc, slot);
        assert!(result.is_ok(), "Send failed: {:?}", result.err());

        time::sleep(Duration::from_millis(100)).await;

        let stats = datagram.stats();
        assert_eq!(stats.packets_sent.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn test_datagram_multiple_packets() {
        init_tests();

        let ssrc = Ssrc(3);
        let slot = Slot::new(1);
        let server_addr = start_test_server().await;
        let client = QuicClient::new(Path::new(".certs/cert.pem")).await.unwrap();
        let conn = client.connect(server_addr, "localhost").await.unwrap();

        let mut datagram = Datagram::new(conn).with_opus(slot);

        for i in 0..5 {
            let data = format!("Packet {}", i);
            let result = datagram.send_opus(data.as_bytes(), ssrc, slot);
            assert!(
                result.is_ok(),
                "Failed to send packet {}: {:?}",
                i,
                result.err()
            );
        }

        time::sleep(Duration::from_millis(100)).await;

        let stats = datagram.stats();
        assert_eq!(stats.packets_sent.load(Ordering::Relaxed), 5);
    }

    #[tokio::test]
    async fn test_datagram_different_types() {
        init_tests();

        let ssrc = Ssrc(3);
        let slot = Slot::new(1);
        let server_addr = start_test_server().await;
        let client = QuicClient::new(Path::new(".certs/cert.pem")).await.unwrap();
        let conn = client.connect(server_addr, "localhost").await.unwrap();

        let mut datagram = Datagram::new(conn).with_opus(slot);

        let result1 = datagram.send_opus(b"voice data", ssrc, slot);
        let result2 = datagram.send_h264(b"video data", false, ssrc, slot);

        assert!(result1.is_ok(), "Voice send failed: {:?}", result1.err());
        assert!(result2.is_ok(), "Video send failed: {:?}", result2.err());

        time::sleep(Duration::from_millis(100)).await;
    }

    #[tokio::test]
    async fn test_datagram_with_flags() {
        init_tests();

        let ssrc = Ssrc(3);
        let slot = Slot::new(1);
        let server_addr = start_test_server().await;
        let client = QuicClient::new(Path::new(".certs/cert.pem")).await.unwrap();
        let conn = client.connect(server_addr, "localhost").await.unwrap();

        let mut datagram = Datagram::new(conn).with_opus(slot);

        let result1 = datagram.send_opus(b"normal", ssrc, slot);
        let result2 = datagram.send_opus_keyframe(b"keyframe", ssrc, slot);
        let result3 = datagram.send_opus_with_fec(b"with fec", ssrc, slot);

        assert!(result1.is_ok(), "Normal send failed: {:?}", result1.err());
        assert!(result2.is_ok(), "Keyframe send failed: {:?}", result2.err());
        assert!(result3.is_ok(), "FEC send failed: {:?}", result3.err());

        time::sleep(Duration::from_millis(100)).await;

        let stats = datagram.stats();
        assert_eq!(stats.packets_sent.load(Ordering::Relaxed), 3);
    }

    #[tokio::test]
    async fn test_datagram_large_packets_send() {
        init_tests();
        let ssrc = Ssrc(3);
        let slot = Slot::new(1);
        let server_addr = start_test_server().await;
        let client = QuicClient::new(Path::new(".certs/cert.pem")).await.unwrap();
        let conn = client.connect(server_addr, "localhost").await.unwrap();

        let mut datagram = Datagram::new(conn).with_opus(slot);
        let large_data = vec![0xAB; 3000];

        println!("Sending {} bytes in fragments...", large_data.len());
        let result = datagram.send_large(&large_data, 0, DatagramType::Voice, ssrc, slot);

        assert!(result.is_ok(), "send_large failed: {:?}", result.err());

        time::sleep(Duration::from_millis(500)).await;

        let stats = datagram.stats();
        let packets_sent = stats.packets_sent.load(Ordering::Relaxed);

        println!("Sent {} fragments", packets_sent);
        assert_eq!(packets_sent, 3, "Should have sent 3 fragments");
    }

    #[tokio::test]
    async fn test_datagram_multiple_clients() {
        init_tests();

        let server_addr = start_test_server().await;

        let client1 = QuicClient::new(Path::new(".certs/cert.pem")).await.unwrap();
        let client2 = QuicClient::new(Path::new(".certs/cert.pem")).await.unwrap();
        let client3 = QuicClient::new(Path::new(".certs/cert.pem")).await.unwrap();

        let conn1 = client1.connect(server_addr, "localhost").await.unwrap();
        let conn2 = client2.connect(server_addr, "localhost").await.unwrap();
        let conn3 = client3.connect(server_addr, "localhost").await.unwrap();

        let ssrc1 = Ssrc(40);
        let ssrc2 = Ssrc(50);
        let ssrc3 = Ssrc(60);
        let slot = Slot::new(1);

        let mut voice1 = Datagram::new(conn1).with_opus(slot);
        let mut voice2 = Datagram::new(conn2).with_opus(slot);
        let mut voice3 = Datagram::new(conn3).with_opus(slot);

        let result1 = voice1.send_opus(b"from client 1", ssrc1, slot);
        let result2 = voice2.send_opus(b"from client 2", ssrc2, slot);
        let result3 = voice3.send_opus(b"from client 3", ssrc3, slot);

        assert!(result1.is_ok(), "Client1 send failed: {:?}", result1.err());
        assert!(result2.is_ok(), "Client2 send failed: {:?}", result2.err());
        assert!(result3.is_ok(), "Client3 send failed: {:?}", result3.err());

        time::sleep(Duration::from_millis(200)).await;
    }

    #[tokio::test]
    async fn test_datagram_stats() {
        init_tests();

        let ssrc = Ssrc(3);
        let slot = Slot::new(1);

        let server_addr = start_test_server().await;
        let client = QuicClient::new(Path::new(".certs/cert.pem")).await.unwrap();
        let conn = client.connect(server_addr, "localhost").await.unwrap();

        let mut datagram = Datagram::new(conn).with_opus(slot);

        for i in 0..10 {
            let result = datagram.send_opus(format!("data {}", i).as_bytes(), ssrc, slot);
            assert!(
                result.is_ok(),
                "Failed to send packet {}: {:?}",
                i,
                result.err()
            );
        }

        time::sleep(Duration::from_millis(200)).await;

        let stats = datagram.stats();
        assert_eq!(stats.packets_sent.load(Ordering::Relaxed), 10);
        assert!(stats.bytes_sent.load(Ordering::Relaxed) > 0);

        println!(
            "Stats: packets={}, bytes={}",
            stats.packets_sent.load(Ordering::Relaxed),
            stats.bytes_sent.load(Ordering::Relaxed)
        );
    }

    #[tokio::test]
    async fn test_datagram_heartbeat() {
        init_tests();

        let ssrc = Ssrc(3);
        let slot = Slot::new(1);

        let server_addr = start_test_server().await;
        let client = QuicClient::new(Path::new(".certs/cert.pem")).await.unwrap();
        let conn = client.connect(server_addr, "localhost").await.unwrap();

        let mut datagram = Datagram::new(conn).with_opus(slot);
        let result = datagram.send(b"ping", 0, DatagramType::Heartbeat, ssrc, slot);

        assert!(result.is_ok(), "Heartbeat send failed: {:?}", result.err());

        time::sleep(Duration::from_millis(100)).await;
    }

    #[tokio::test]
    async fn test_fragment_assembler() {
        let mut assembler = FragmentAssembler::new();

        let data1 = Bytes::from("part1");
        let data2 = Bytes::from("part2");
        let data3 = Bytes::from("part3");

        let result1 = assembler.push_fragment(1, data1, false);
        assert!(result1.is_none());

        let result2 = assembler.push_fragment(1, data2, false);
        assert!(result2.is_none());

        let result3 = assembler.push_fragment(1, data3, true);
        assert!(result3.is_some());

        let assembled = result3.unwrap();
        assert_eq!(assembled, Bytes::from("part1part2part3"));
    }

    #[tokio::test]
    async fn test_max_payload_size() {
        init_tests();

        let server_addr = start_test_server().await;
        let client = QuicClient::new(Path::new(".certs/cert.pem")).await.unwrap();
        let conn = client.connect(server_addr, "localhost").await.unwrap();

        let slot = Slot::new(1);

        let datagram = Datagram::new(conn).with_opus(slot);
        let max_payload = datagram.max_payload_size();

        println!("Max payload size: {} bytes", max_payload);
        assert!(max_payload > 0, "Max payload size should be > 0");
        assert!(
            max_payload <= MIN_MTU - DATAGRAM_HEADER_SIZE,
            "Max payload too large"
        );
    }

    #[tokio::test]
    async fn test_send_max_payload() {
        init_tests();

        let ssrc = Ssrc(3);
        let slot = Slot::new(1);

        let server_addr = start_test_server().await;
        let client = QuicClient::new(Path::new(".certs/cert.pem")).await.unwrap();
        let conn = client.connect(server_addr, "localhost").await.unwrap();

        let mut datagram = Datagram::new(conn).with_opus(slot);
        let max_payload = datagram.max_payload_size();

        let data = vec![0xAB; max_payload];
        let result = datagram.send_opus(&data, ssrc, slot);

        assert!(
            result.is_ok(),
            "Failed to send max payload: {:?}",
            result.err()
        );

        time::sleep(Duration::from_millis(100)).await;

        let stats = datagram.stats();
        assert_eq!(stats.packets_sent.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn test_send_too_large() {
        init_tests();

        let ssrc = Ssrc(3);
        let slot = Slot::new(1);

        let server_addr = start_test_server().await;
        let client = QuicClient::new(Path::new(".certs/cert.pem")).await.unwrap();
        let conn = client.connect(server_addr, "localhost").await.unwrap();

        let mut datagram = Datagram::new(conn).with_opus(slot);
        let max_payload = datagram.max_payload_size();

        let data = vec![0xAB; max_payload + 1];
        let result = datagram.send_opus(&data, ssrc, slot);

        assert!(
            result.is_err(),
            "Should have failed to send too large payload"
        );
        match result {
            Err(Error::DatagramTooLarge { size, max, .. }) => {
                assert_eq!(size, max_payload + 1);
                assert_eq!(max, max_payload);
            }
            _ => panic!("Wrong error type"),
        }
    }

    // ========== ВСПОМОГАТЕЛЬНЫЕ ФУНКЦИИ ==========

    async fn start_test_server() -> SocketAddr {
        let server = QuicServer::new(
            "127.0.0.1:0".parse().unwrap(),
            Path::new(".certs/cert.pem"),
            Path::new(".certs/key.pem"),
        )
        .await
        .unwrap();

        let addr = server.local_addr().unwrap();

        tokio::spawn(async move {
            server.run(handle_test_connection, ()).await.unwrap();
        });

        time::sleep(Duration::from_millis(50)).await;
        addr
    }

    async fn handle_test_connection(connection: quinn::Connection, _state: ()) -> Result<()> {
        info!(
            "Test server: client connected from {}",
            connection.remote_address()
        );

        let slot = Slot::new(1);

        let datagram = Datagram::new(connection).with_opus(slot);

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    Some(dgram) = datagram.receive() => {
                        info!("Test server received voice: seq={}, size={}",
                            dgram.sequence, dgram.data.len());
                    }
                    Some(dgram) = datagram.receive() => {
                        info!("Test server received video: seq={}, size={}",
                            dgram.sequence, dgram.data.len());
                    }
                    Some(dgram) = datagram.receive() => {
                        info!("Test server received heartbeat: seq={}", dgram.sequence);
                    }
                    else => break,
                }
            }
        });

        Ok(())
    }
}
