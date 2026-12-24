use bytes::{Bytes, BytesMut};
use lib_protocol::Identity;
use rustc_hash::FxHashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use tracing::info;

use super::{
    DatagramReceiver,
    header::{DATAGRAM_HEADER_SIZE, DatagramHeader, MAX_DATAGRAM_SIZE, MAX_PAYLOAD_SIZE},
    packet::ReceivedDatagram,
    slot::StreamState,
    stats::DatagramStats,
    types::{DatagramFlags, DatagramType},
};
use crate::traits::DatagramTransport;
use crate::{Error, Result};

pub struct DatagramSender<T: DatagramTransport> {
    transport: T,
    buf: BytesMut,
    stats: Arc<DatagramStats>,
    /// Состояние потоков по полной `Identity` (`ssrc` + `slot`): два плагина с одинаковым
    /// слотом больше не делят счётчик пакетов.
    streams: FxHashMap<Identity, StreamState>,
}

impl<T: DatagramTransport + Clone> DatagramSender<T> {
    pub fn new(transport: T, stats: Arc<DatagramStats>) -> Self {
        Self {
            transport,
            buf: BytesMut::with_capacity(MAX_DATAGRAM_SIZE),
            stats,
            streams: FxHashMap::default(),
        }
    }

    /// Порождает связанный `DatagramReceiver`, разделяющий тот же транспорт
    /// и общий контекст статистики.
    #[inline(always)]
    pub fn get_receiver(&self) -> DatagramReceiver<T> {
        DatagramReceiver::new(self.transport.clone(), self.stats.clone())
    }

    /// Регистрирует исходящий поток. `clock_rate` — тактовая частота таймстампов (аудио 48 кГц).
    pub fn add_stream(&mut self, identity: Identity, clock_rate: u32, packet_interval_ms: u32) {
        self.streams
            .insert(identity, StreamState::new(clock_rate, packet_interval_ms));
    }

    pub fn remove_stream(&mut self, identity: Identity) {
        self.streams.remove(&identity);
    }

    pub fn set_stream_enabled(&mut self, identity: Identity, enabled: bool) {
        if let Some(state) = self.streams.get_mut(&identity) {
            state.enabled = enabled;
        }
    }

    /// Новый случайный опорный таймстамп потока.
    pub fn reset_stream_timestamp(&mut self, identity: Identity) {
        if let Some(state) = self.streams.get_mut(&identity) {
            state.reset_timestamp();
        }
    }

    /// Состояние потока (тесты и диагностика).
    pub fn stream(&self, identity: Identity) -> Option<&StreamState> {
        self.streams.get(&identity)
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
        match self.transport.send_datagram_inner(packet).await {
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
                Err(e)
            }
        }
    }

    /// Отправка с автоматическим таймстампом (растёт на интервал пакета за каждый вызов).
    pub async fn send(
        &mut self,
        payload: &[u8],
        flags: DatagramFlags,
        typ: DatagramType,
        identity: Identity,
    ) -> Result<u32> {
        self.send_inner(payload, flags, typ, identity, None).await
    }

    /// Отправка с **явной позицией в медиапотоке**: `media_position` — число отсчётов (на канал)
    /// от начала потока до первого отсчёта пакета. RTP-таймстамп = `base + media_position`,
    /// поэтому пропуски (DTX, сброшенные кадры, пропущенные тики) отражаются в таймстампе, а не
    /// теряются, и оценка джиттера у получателя остаётся корректной.
    pub async fn send_at(
        &mut self,
        payload: &[u8],
        flags: DatagramFlags,
        typ: DatagramType,
        identity: Identity,
        media_position: u64,
    ) -> Result<u32> {
        self.send_inner(payload, flags, typ, identity, Some(media_position))
            .await
    }

    async fn send_inner(
        &mut self,
        payload: &[u8],
        flags: DatagramFlags,
        typ: DatagramType,
        identity: Identity,
        media_position: Option<u64>,
    ) -> Result<u32> {
        if payload.len() > self.max_payload_size() {
            return Err(Error::DatagramTooLarge {
                size: payload.len(),
                max: MAX_PAYLOAD_SIZE,
                header_size: DATAGRAM_HEADER_SIZE,
                total_max: MAX_DATAGRAM_SIZE,
            });
        }

        let state = self
            .streams
            .get_mut(&identity)
            .ok_or(Error::SlotNotFound(identity.slot()))?;

        if !state.enabled {
            return Err(Error::SlotDisabled(identity.slot()));
        }

        let seq = state.next_sequence();
        let timestamp = match media_position {
            Some(position) => state.timestamp_at(position),
            None => state.next_timestamp(),
        };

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

        let max_payload = self.max_payload_size();
        let state = self
            .streams
            .get_mut(&identity)
            .ok_or(Error::SlotNotFound(identity.slot()))?;

        if !state.enabled {
            return Err(Error::SlotDisabled(identity.slot()));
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

    /// Голос с явной позицией в медиапотоке (см. [`Self::send_at`]).
    #[inline(always)]
    pub async fn send_opus_at(
        &mut self,
        opus_data: &[u8],
        identity: Identity,
        media_position: u64,
    ) -> Result<u32> {
        self.send_at(
            opus_data,
            DatagramFlags::empty(),
            DatagramType::Voice,
            identity,
            media_position,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::traits::{DatagramTransport, MaybeSend};
    use lib_protocol::{Slot, Ssrc};
    use lib_utils::test::target_test;
    use std::future::Future;
    use std::pin::pin;
    use std::sync::Mutex;
    use std::task::{Context, Poll, Waker};

    use crate::datagram::header::DatagramHeader;

    /// Транспорт, запоминающий отправленные датаграммы.
    #[derive(Clone, Default)]
    struct Capture {
        sent: Arc<Mutex<Vec<Bytes>>>,
    }

    impl Capture {
        fn headers(&self) -> Vec<DatagramHeader> {
            self.sent
                .lock()
                .unwrap()
                .iter()
                .map(|b| DatagramHeader::from_bytes(b).unwrap())
                .collect()
        }
    }

    impl DatagramTransport for Capture {
        fn send_datagram_inner(&self, data: Bytes) -> impl Future<Output = Result<()>> + MaybeSend {
            self.sent.lock().unwrap().push(data);
            async { Ok(()) }
        }

        fn receive_datagram_inner(&self) -> impl Future<Output = Result<Bytes>> + MaybeSend {
            std::future::pending()
        }
    }

    fn block_on<F: Future>(f: F) -> F::Output {
        let mut cx = Context::from_waker(Waker::noop());
        let mut f = pin!(f);
        loop {
            if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
                return v;
            }
        }
    }

    fn sender() -> (DatagramSender<Capture>, Capture) {
        let cap = Capture::default();
        (
            DatagramSender::new(cap.clone(), Arc::new(DatagramStats::default())),
            cap,
        )
    }

    fn id(ssrc: u32, slot: u16) -> Identity {
        Identity(Ssrc(ssrc), Slot(slot))
    }

    fn pin_stream(s: &mut DatagramSender<Capture>, identity: Identity, seq: u32, base: u32) {
        s.streams
            .insert(identity, StreamState::with_start(48_000, 20, seq, base));
    }

    #[target_test]
    fn explicit_position_becomes_rtp_timestamp_with_base() {
        let (mut s, cap) = sender();
        let a = id(1, 0);
        pin_stream(&mut s, a, 100, 1_000_000);

        block_on(s.send_opus_at(b"x", a, 0)).unwrap();
        block_on(s.send_opus_at(b"x", a, 960)).unwrap();
        block_on(s.send_opus_at(b"x", a, 1920)).unwrap();

        let h = cap.headers();
        assert_eq!(
            h.iter().map(|h| h.timestamp).collect::<Vec<_>>(),
            [1_000_000, 1_000_960, 1_001_920]
        );
        assert_eq!(
            h.iter().map(|h| h.sequence).collect::<Vec<_>>(),
            [100, 101, 102]
        );
    }

    #[target_test]
    fn gaps_in_media_position_show_up_in_timestamp_but_not_in_sequence() {
        // DTX/пропуск тика: два кадра (40 мс) без пакетов. Номера пакетов идут подряд,
        // а таймстамп прыгает на реально прошедшее время.
        let (mut s, cap) = sender();
        let a = id(1, 0);
        pin_stream(&mut s, a, 0, 0);

        block_on(s.send_opus_at(b"x", a, 0)).unwrap();
        block_on(s.send_opus_at(b"x", a, 960)).unwrap();
        block_on(s.send_opus_at(b"x", a, 960 * 4)).unwrap();

        let h = cap.headers();
        assert_eq!(h[1].timestamp - h[0].timestamp, 960);
        assert_eq!(h[2].timestamp - h[1].timestamp, 960 * 3);
        assert_eq!(h[2].sequence - h[1].sequence, 1);
    }

    #[target_test]
    fn rtp_timestamp_wraps_around_u32() {
        let (mut s, cap) = sender();
        let a = id(1, 0);
        pin_stream(&mut s, a, 0, u32::MAX - 500);

        block_on(s.send_opus_at(b"x", a, 0)).unwrap();
        block_on(s.send_opus_at(b"x", a, 960)).unwrap();

        let h = cap.headers();
        assert_eq!(h[0].timestamp, u32::MAX - 500);
        assert_eq!(h[1].timestamp, 459); // (MAX - 500) + 960 по модулю 2^32
        assert_eq!(h[1].timestamp.wrapping_sub(h[0].timestamp), 960);
    }

    #[target_test]
    fn position_beyond_u32_keeps_wrapping_consistently() {
        // 2^32 отсчётов @48 кГц ≈ 25 часов: позиция u64 корректно сворачивается по модулю.
        let (mut s, cap) = sender();
        let a = id(1, 0);
        pin_stream(&mut s, a, 0, 10);
        let big = (1u64 << 32) + 960;
        block_on(s.send_opus_at(b"x", a, big)).unwrap();
        assert_eq!(cap.headers()[0].timestamp, 10 + 960);
    }

    #[target_test]
    fn streams_with_same_slot_but_different_ssrc_have_independent_counters() {
        // Регресс: состояние раньше ключевалось по `Slot`, и два плагина (разные ssrc,
        // одинаковый слот) делили один счётчик пакетов: приёмник видел «потери» через один.
        let (mut s, cap) = sender();
        let (a, b) = (id(1, 0), id(2, 0));
        pin_stream(&mut s, a, 0, 0);
        pin_stream(&mut s, b, 5000, 777);

        for pos in [0u64, 960, 1920] {
            block_on(s.send_opus_at(b"x", a, pos)).unwrap();
            block_on(s.send_opus_at(b"x", b, pos)).unwrap();
        }

        let h = cap.headers();
        let of = |ssrc: u32| -> Vec<&DatagramHeader> {
            h.iter().filter(|x| x.identity.ssrc().0 == ssrc).collect()
        };
        assert_eq!(
            of(1).iter().map(|x| x.sequence).collect::<Vec<_>>(),
            [0, 1, 2]
        );
        assert_eq!(
            of(2).iter().map(|x| x.sequence).collect::<Vec<_>>(),
            [5000, 5001, 5002]
        );
        assert_eq!(of(2)[0].timestamp, 777);
    }

    #[target_test]
    fn unknown_or_disabled_streams_are_rejected() {
        let (mut s, cap) = sender();
        let a = id(1, 0);
        assert!(matches!(
            block_on(s.send_opus_at(b"x", a, 0)),
            Err(Error::SlotNotFound(_))
        ));
        pin_stream(&mut s, a, 0, 0);
        s.set_stream_enabled(a, false);
        assert!(matches!(
            block_on(s.send_opus_at(b"x", a, 0)),
            Err(Error::SlotDisabled(_))
        ));
        s.set_stream_enabled(a, true);
        block_on(s.send_opus_at(b"x", a, 0)).unwrap();
        assert_eq!(cap.headers().len(), 1);
        s.remove_stream(a);
        assert!(block_on(s.send_opus_at(b"x", a, 960)).is_err());
    }

    #[target_test]
    fn auto_mode_still_advances_by_the_packet_interval() {
        let (mut s, cap) = sender();
        let a = id(1, 0);
        pin_stream(&mut s, a, 0, 100);
        block_on(s.send_opus(b"x", a)).unwrap();
        block_on(s.send_opus(b"x", a)).unwrap();
        let h = cap.headers();
        assert_eq!(h[1].timestamp - h[0].timestamp, 960);
    }
}
