use std::sync::Arc;
use std::sync::atomic::Ordering;

use bytes::{Bytes, BytesMut};
use lib_protocol::{Identity, Slot};
use rustc_hash::FxHashMap;
use tracing::info;
use webtrans::Session;

use super::{
    header::{DATAGRAM_HEADER_SIZE, DatagramHeader},
    packet::ReceivedDatagram,
    slot::SlotState,
    stats::DatagramStats,
    types::{DatagramFlags, DatagramType},
};
use crate::{
    Error, Result,
    datagram::{
        DatagramReceiver,
        header::{MAX_DATAGRAM_SIZE, MAX_PAYLOAD_SIZE},
    },
};

pub struct DatagramSender {
    session: Session,
    buf: BytesMut,
    stats: Arc<DatagramStats>,
    slots: FxHashMap<Slot, SlotState>,
}

impl DatagramSender {
    pub fn new(session: Session, stats: Arc<DatagramStats>) -> Self {
        Self {
            session,
            buf: BytesMut::with_capacity(MAX_DATAGRAM_SIZE),
            stats,
            slots: FxHashMap::default(),
        }
    }

    /// Порождает связанный `DatagramReceiver`, разделяющий то же QUIC-соединение
    /// и общий контекст статистики.
    #[inline(always)]
    pub fn get_receiver(&self) -> DatagramReceiver {
        DatagramReceiver::new(self.session.clone(), self.stats.clone())
    }

    pub fn add_slot(&mut self, slot: Slot, clock_rate: u32, packet_interval_ms: u32) {
        self.slots
            .insert(slot, SlotState::new(clock_rate, packet_interval_ms));
    }

    pub fn remove_slot(&mut self, slot: Slot) {
        self.slots.remove(&slot);
    }

    pub fn set_slot_enabled(&mut self, slot: Slot, enabled: bool) {
        if let Some(state) = self.slots.get_mut(&slot) {
            state.enabled = enabled;
        }
    }

    pub fn reset_slot_timestamp(&mut self, slot: Slot) {
        if let Some(state) = self.slots.get_mut(&slot) {
            state.rtp_timestamp = rand::random::<u32>();
        }
    }

    #[inline(always)]
    pub const fn max_payload_size(&self) -> usize {
        MAX_PAYLOAD_SIZE
    }

    #[inline(always)]
    pub fn stats(&self) -> Arc<DatagramStats> {
        self.stats.clone()
    }

    #[inline(always)]
    pub fn reset_stats(&self) {
        self.stats.packets_sent.store(0, Ordering::Relaxed);
        self.stats.packets_received.store(0, Ordering::Relaxed);
        self.stats.bytes_sent.store(0, Ordering::Relaxed);
        self.stats.bytes_received.store(0, Ordering::Relaxed);
        self.stats.send_errors.store(0, Ordering::Relaxed);
        self.stats.recv_errors.store(0, Ordering::Relaxed);
    }

    #[inline(always)]
    fn prepare_packet(
        &mut self,
        payload: &[u8],
        flags: DatagramFlags,
        sequence: u32,
        typ: DatagramType,
        identity: Identity,
        timestamp: u32,
    ) -> Bytes {
        let header = DatagramHeader {
            typ,
            flags,
            identity,
            sequence,
            timestamp,
        };

        let total_size = DATAGRAM_HEADER_SIZE + payload.len();
        self.buf.reserve(total_size);
        self.buf.extend_from_slice(&header.to_bytes());
        self.buf.extend_from_slice(payload);

        self.buf.split().freeze()
    }

    #[inline(always)]
    async fn send_packet(&self, packet: Bytes, payload_len: usize) -> Result<()> {
        #[cfg(not(target_arch = "wasm32"))]
        let send_packet = self.session.send_datagram(packet);

        #[cfg(target_arch = "wasm32")]
        let send_packet = self.session.send_datagram(packet).await;

        match send_packet {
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
                Err(Error::DatagramSendFailed(e.to_string()))
            }
        }
    }

    pub async fn send(
        &mut self,
        payload: &[u8],
        flags: DatagramFlags,
        typ: DatagramType,
        identity: Identity,
    ) -> Result<u32> {
        if payload.len() > self.max_payload_size() {
            return Err(Error::DatagramTooLarge {
                size: payload.len(),
                max: MAX_PAYLOAD_SIZE,
                header_size: DATAGRAM_HEADER_SIZE,
                total_max: MAX_DATAGRAM_SIZE,
            });
        }

        let slot = identity.slot();

        let state = self.slots.get_mut(&slot).ok_or(Error::SlotNotFound(slot))?;

        if !state.enabled {
            return Err(Error::SlotDisabled(slot));
        }

        let seq = state.next_sequence();
        let timestamp = state.next_timestamp();

        let packet = self.prepare_packet(payload, flags, seq, typ, identity, timestamp);
        self.send_packet(packet, payload.len()).await.map(|_| seq)
    }

    pub async fn forward(
        &mut self,
        datagram: ReceivedDatagram,
        new_identity: Identity,
    ) -> Result<u32> {
        let data_len = datagram.data.len();
        if data_len > self.max_payload_size() {
            return Err(Error::DatagramTooLarge {
                size: data_len,
                max: MAX_PAYLOAD_SIZE,
                header_size: DATAGRAM_HEADER_SIZE,
                total_max: MAX_DATAGRAM_SIZE,
            });
        }

        let seq = datagram.sequence;
        let header = DatagramHeader {
            typ: datagram.typ,
            flags: datagram.flags,
            timestamp: datagram.timestamp,
            sequence: seq,
            identity: new_identity,
        };

        let total_size = DATAGRAM_HEADER_SIZE + data_len;
        self.buf.reserve(total_size);
        self.buf.extend_from_slice(&header.to_bytes());
        self.buf.extend_from_slice(&datagram.data);

        let packet = self.buf.split().freeze();
        self.send_packet(packet, data_len).await.map(|_| seq)
    }

    pub async fn send_large(
        &mut self,
        payload: &[u8],
        flags: DatagramFlags,
        typ: DatagramType,
        identity: Identity,
    ) -> Result<u32> {
        if payload.len() <= self.max_payload_size() {
            return self.send(payload, flags, typ, identity).await;
        }

        let slot = identity.slot();

        let max_payload = self.max_payload_size();
        let state = self.slots.get_mut(&slot).ok_or(Error::SlotNotFound(slot))?;

        if !state.enabled {
            return Err(Error::SlotDisabled(slot));
        }

        let total_chunks = (payload.len() + max_payload - 1) / max_payload;
        let first_seq = state.seq;
        state.seq = state.seq.wrapping_add(total_chunks as u32);
        let timestamp = state.next_timestamp();

        for (i, chunk) in payload.chunks(max_payload).enumerate() {
            let seq = first_seq.wrapping_add(i as u32);
            let mut frag_flags = flags | DatagramFlags::FRAGMENT;

            if i == total_chunks - 1 {
                frag_flags |= DatagramFlags::LAST_FRAGMENT;
            }

            info!(
                "CHUNK {}: len={}, total_packet={}",
                i,
                chunk.len(),
                DATAGRAM_HEADER_SIZE + chunk.len()
            );

            let packet = self.prepare_packet(chunk, frag_flags, seq, typ, identity, timestamp);
            self.send_packet(packet, chunk.len()).await?;
        }

        Ok(first_seq)
    }

    #[inline(always)]
    pub async fn send_opus(&mut self, opus_data: &[u8], identity: Identity) -> Result<u32> {
        self.send(
            opus_data,
            DatagramFlags::empty(),
            DatagramType::Voice,
            identity,
        )
        .await
    }

    pub async fn send_opus_with_fec(
        &mut self,
        opus_data: &[u8],
        identity: Identity,
    ) -> Result<u32> {
        let fec = Self::calculate_fec(opus_data);
        let mut data_with_fec = BytesMut::with_capacity(opus_data.len() + 4);
        data_with_fec.extend_from_slice(opus_data);
        data_with_fec.extend_from_slice(&fec);
        self.send(
            &data_with_fec,
            DatagramFlags::FEC,
            DatagramType::Voice,
            identity,
        )
        .await
    }

    #[inline(always)]
    pub async fn send_opus_keyframe(
        &mut self,
        opus_data: &[u8],
        identity: Identity,
    ) -> Result<u32> {
        self.send(
            opus_data,
            DatagramFlags::KEYFRAME,
            DatagramType::Voice,
            identity,
        )
        .await
    }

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

    #[inline(always)]
    pub async fn send_h264(
        &mut self,
        h264_data: &[u8],
        is_keyframe: bool,
        identity: Identity,
    ) -> Result<u32> {
        let flags = if is_keyframe {
            DatagramFlags::KEYFRAME
        } else {
            DatagramFlags::empty()
        };
        self.send(h264_data, flags, DatagramType::Video, identity)
            .await
    }
}
