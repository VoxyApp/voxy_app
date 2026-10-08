use std::sync::Arc;
use std::sync::atomic::Ordering;

use bytes::{Bytes, BytesMut};
use lib_protocol::{Identity, Slot};
use quinn::Connection;
use rustc_hash::FxHashMap;

use super::{
    header::{DATAGRAM_HEADER_SIZE, DatagramHeader, MIN_MTU},
    packet::ReceivedDatagram,
    slot::SlotState,
    stats::DatagramStats,
    types::{DatagramFlags, DatagramType},
};
use crate::{Error, Result, datagram::DatagramReceiver};

#[derive(Debug)]
pub struct DatagramSender {
    connection: Connection,
    buf: BytesMut,
    stats: Arc<DatagramStats>,
    max_payload: usize,
    slots: FxHashMap<Slot, SlotState>,
}

impl DatagramSender {
    pub fn new(connection: Connection, stats: Arc<DatagramStats>) -> Self {
        let max_payload = connection
            .max_datagram_size()
            .unwrap_or(MIN_MTU)
            .saturating_sub(DATAGRAM_HEADER_SIZE);

        Self {
            connection,
            buf: BytesMut::with_capacity(MIN_MTU),
            stats,
            max_payload,
            slots: FxHashMap::default(),
        }
    }

    /// Порождает связанный `DatagramReceiver`, разделяющий то же QUIC-соединение
    /// и общий контекст статистики.
    #[inline(always)]
    pub fn get_receiver(&self) -> DatagramReceiver {
        DatagramReceiver::new(self.connection.clone(), self.stats.clone())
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
    pub fn max_payload_size(&self) -> usize {
        self.max_payload
    }

    #[inline(always)]
    pub fn is_supported(&self) -> bool {
        self.connection.max_datagram_size().is_some()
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

    pub fn send(
        &mut self,
        payload: &[u8],
        flags: DatagramFlags,
        typ: DatagramType,
        identity: Identity,
    ) -> Result<u32> {
        if payload.len() > self.max_payload {
            return Err(Error::DatagramTooLarge {
                size: payload.len(),
                max: self.max_payload,
                header_size: DATAGRAM_HEADER_SIZE,
                total_max: self.max_payload + DATAGRAM_HEADER_SIZE,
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
        self.send_packet(packet, payload.len()).map(|_| seq)
    }

    pub fn forward(&mut self, datagram: ReceivedDatagram, new_identity: Identity) -> Result<u32> {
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
        self.send_packet(packet, data_len).map(|_| seq)
    }

    pub fn send_large(
        &mut self,
        payload: &[u8],
        flags: DatagramFlags,
        typ: DatagramType,
        identity: Identity,
    ) -> Result<u32> {
        if payload.len() <= self.max_payload {
            return self.send(payload, flags, typ, identity);
        }

        let slot = identity.slot();

        let max_payload = self.max_payload;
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

            let packet = self.prepare_packet(chunk, frag_flags, seq, typ, identity, timestamp);
            self.send_packet(packet, chunk.len())?;
        }

        Ok(first_seq)
    }

    #[inline(always)]
    pub fn send_opus(&mut self, opus_data: &[u8], identity: Identity) -> Result<u32> {
        self.send(
            opus_data,
            DatagramFlags::empty(),
            DatagramType::Voice,
            identity,
        )
    }

    pub fn send_opus_with_fec(&mut self, opus_data: &[u8], identity: Identity) -> Result<u32> {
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
    }

    #[inline(always)]
    pub fn send_opus_keyframe(&mut self, opus_data: &[u8], identity: Identity) -> Result<u32> {
        self.send(
            opus_data,
            DatagramFlags::KEYFRAME,
            DatagramType::Voice,
            identity,
        )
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
    pub fn send_h264(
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
    }
}
