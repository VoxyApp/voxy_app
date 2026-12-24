//! Сетевые RT-ноды (`NetInNode`, `NetOutNode`) поверх `StreamRx` и `spsc`.
//!
//! `GlobalNet` (async-задача вне RT) раскладывает входящие датаграммы по `Identity`
//! напрямую в `spsc::Tx<NetPacket>` нужной `NetInNode` и забирает закодированные пакеты
//! из `spsc::Rx<EncodedPacket>` от `NetOutNode`.

use lib_protocol::Identity;
use lib_protocol::bytes::Bytes;
use lib_transport::datagram::DatagramFlags;
use vibraudio::core::Channels;

use crate::audio::converters::channel::{ChannelConverter, ChannelConverterTrait};
use crate::audio::decoder::AudioDecoder;
use crate::audio::decoder::opus::{OpusDecoder, OpusDecoderConfig};
use crate::audio::encoder::AudioEncoder;
use crate::audio::encoder::opus::OpusEncoder;
use crate::audio::{OPUS_MAX_PACKET_SIZE, OPUS_SAMPLE_RATE};
use crate::engine::{
    AudioPcmKind, AudioPrepareCtx, AudioProcessCtx, Node, NodeSpec, PcmFrame, PortSpec, RxConfig,
    RxEvent, StreamRx, spsc,
};

/// Входящий сжатый пакет на границе `GlobalNet -> RT`.
#[derive(Debug, Clone)]
pub struct NetPacket {
    pub seq: u32,
    pub timestamp: u32,
    /// Монотонное время прихода пакета в мкс (для оценки джиттера RFC 3550).
    pub arrival_us: u64,
    /// Флаги датаграммы (например, признак шифрования / служебные флаги).
    pub flags: DatagramFlags,
    pub payload: Bytes,
}

/// Исходящий сжатый пакет на границе `RT -> GlobalNet`.
///
/// Фиксированный буфер `[u8; OPUS_MAX_PACKET_SIZE]` позволяет отправлять пакеты
/// с RT-потока без heap-аллокаций.
#[derive(Clone)]
pub struct EncodedPacket {
    pub identity: Identity,
    /// Позиция первого отсчёта пакета в медиапотоке (отсчётов на канал от начала потока).
    /// RTP-таймстамп и номер пакета назначает транспорт (`DatagramSender::send_opus_at`).
    pub media_position: u64,
    pub len: usize,
    pub data: [u8; OPUS_MAX_PACKET_SIZE],
}

impl EncodedPacket {
    #[inline]
    pub fn as_slice(&self) -> &[u8] {
        &self.data[..self.len]
    }
}

/// Создаёт неблокирующую пару для подачи пакетов от `GlobalNet` в `NetInNode`.
pub fn net_in_channel(capacity: usize) -> (spsc::Tx<NetPacket>, spsc::Rx<NetPacket>) {
    spsc::channel(capacity)
}

/// Создаёт неблокирующую пару для отправки закодированных пакетов из `NetOutNode` в `GlobalNet`.
pub fn net_out_channel(capacity: usize) -> (spsc::Tx<EncodedPacket>, spsc::Rx<EncodedPacket>) {
    spsc::channel(capacity)
}

/// Источник сетевого аудио внутри RT-графа.
pub struct NetInNode {
    identity: Identity,
    rx: spsc::Rx<NetPacket>,
    stream_rx: StreamRx<Bytes>,
    decoder: OpusDecoder,
    #[allow(dead_code)]
    channels: Channels,
    scratch: Box<[f32]>,
    dropped_encrypted: u64,
}

impl NetInNode {
    pub fn new(
        identity: Identity,
        rx: spsc::Rx<NetPacket>,
        decoder_cfg: &OpusDecoderConfig,
        rx_cfg: RxConfig,
    ) -> crate::Result<Self> {
        let decoder = OpusDecoder::new(decoder_cfg)?;
        let channels = if decoder_cfg.channels == 2 {
            Channels::Stereo
        } else {
            Channels::Mono
        };
        Ok(Self {
            identity,
            rx,
            stream_rx: StreamRx::new(rx_cfg),
            decoder,
            channels,
            scratch: Box::new([]),
            dropped_encrypted: 0,
        })
    }

    #[inline]
    pub fn identity(&self) -> Identity {
        self.identity
    }

    #[inline]
    pub fn stream_rx(&self) -> &StreamRx<Bytes> {
        &self.stream_rx
    }

    #[inline]
    pub fn dropped_encrypted(&self) -> u64 {
        self.dropped_encrypted
    }
}

impl Node<AudioPcmKind> for NetInNode {
    fn spec(&self) -> NodeSpec {
        NodeSpec {
            name: "net_in",
            inputs: &[],
            output: Some(PortSpec::PCM_PLAIN),
            latency_frames: 0,
        }
    }

    fn prepare(&mut self, ctx: &AudioPrepareCtx) {
        if self.scratch.len() != ctx.frame_samples {
            self.scratch = vec![0.0f32; ctx.frame_samples].into_boxed_slice();
        }
    }

    fn process(&mut self, _ctx: &AudioProcessCtx, _inputs: &[PcmFrame], out: &mut [f32]) {
        // 1. Забираем все пришедшие от GlobalNet пакеты в детерминированный StreamRx.
        while let Some(pkt) = self.rx.try_pop() {
            // Пока нет отдельной Decrypt-ноды, пробрасываем флаги здесь;
            // если нужно строго отбрасывать зашифрованные пакеты — проверь нужный флаг DatagramFlags.
            let _flags = pkt.flags;
            self.stream_rx
                .push(pkt.seq, pkt.timestamp, pkt.arrival_us, pkt.payload);
        }

        // 2. Ровно один кадр воспроизведения на тик RT-графа.
        match self.stream_rx.pop() {
            RxEvent::Packet(bytes) => {
                if self.decoder.decode(&bytes, out).is_err() {
                    out.fill(0.0);
                }
            }
            RxEvent::Conceal => {
                // C2 закрыт: потеря не вешает поток. Когда в OpusDecoder появится decode_plc(out),
                // можно вызывать его здесь вместо тишины.
                out.fill(0.0);
            }
            RxEvent::Silence => {
                out.fill(0.0);
            }
        }
    }
}

/// Приёмник сетевого аудио внутри RT-графа.
pub struct NetOutNode {
    identity: Identity,
    tx: spsc::Tx<EncodedPacket>,
    encoder: OpusEncoder,
    target_channels: Channels,
    one_to_two: ChannelConverter,
    two_to_one: ChannelConverter,
    conv_buf: Box<[f32]>,
    dropped_packets: u64,
}

impl NetOutNode {
    pub fn new(
        identity: Identity,
        tx: spsc::Tx<EncodedPacket>,
        encoder: OpusEncoder,
        target_channels: Channels,
    ) -> Self {
        Self {
            identity,
            tx,
            encoder,
            target_channels,
            one_to_two: ChannelConverter::new(Channels::Mono, Channels::Stereo),
            two_to_one: ChannelConverter::new(Channels::Stereo, Channels::Mono),
            conv_buf: Box::new([]),
            dropped_packets: 0,
        }
    }

    #[inline]
    pub fn identity(&self) -> Identity {
        self.identity
    }

    #[inline]
    pub fn dropped_packets(&self) -> u64 {
        self.dropped_packets
    }
}

impl Node<AudioPcmKind> for NetOutNode {
    fn spec(&self) -> NodeSpec {
        NodeSpec {
            name: "net_out",
            inputs: &[PortSpec::PCM_PLAIN],
            output: None,
            latency_frames: 0,
        }
    }

    fn prepare(&mut self, ctx: &AudioPrepareCtx) {
        let max_len = ctx.frame_samples.max(ctx.frame_samples * 2);
        if self.conv_buf.len() < max_len {
            self.conv_buf = vec![0.0f32; max_len].into_boxed_slice();
        }
    }

    fn process(&mut self, _ctx: &AudioProcessCtx, inputs: &[PcmFrame], _out: &mut [f32]) {
        let Some(frame) = inputs.first() else {
            return;
        };
        if frame.sample_rate != OPUS_SAMPLE_RATE as u32 {
            return;
        }

        let pcm: &[f32] = match (frame.channels, self.target_channels) {
            (Channels::Mono, Channels::Stereo) => {
                let n = self.one_to_two.process(&frame.samples, &mut self.conv_buf);
                &self.conv_buf[..n]
            }
            (Channels::Stereo, Channels::Mono) => {
                let n = self.two_to_one.process(&frame.samples, &mut self.conv_buf);
                &self.conv_buf[..n]
            }
            (a, b) if a == b => &frame.samples,
            _ => return,
        };

        let mut pkt = EncodedPacket {
            identity: self.identity,
            media_position: frame.timestamp,
            len: 0,
            data: [0u8; OPUS_MAX_PACKET_SIZE],
        };

        let Ok(encoded_len) = self.encoder.encode(pcm, &mut pkt.data) else {
            return;
        };
        pkt.len = encoded_len;

        if self.tx.try_push(pkt).is_err() {
            self.dropped_packets = self.dropped_packets.saturating_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::FramePool;
    use crate::engine::node::{AudioPrepareCtx, AudioProcessCtx, Node};
    use lib_protocol::{Slot, Ssrc};
    use lib_utils::test::target_test;

    const FRAME: usize = 960;

    fn tone(pool: &mut FramePool, id: Identity, position: u64) -> PcmFrame {
        let mut f = pool
            .produce_frame(FRAME, OPUS_SAMPLE_RATE as u32, Channels::Mono, id, |b| {
                for (i, s) in b.iter_mut().enumerate() {
                    *s = 0.3 * (2.0 * std::f32::consts::PI * 300.0 * i as f32 / 48_000.0).sin();
                }
            })
            .unwrap();
        f.timestamp = position;
        f
    }

    fn ctx(id: Identity) -> AudioProcessCtx {
        AudioProcessCtx {
            sample_rate: OPUS_SAMPLE_RATE as u32,
            channels: Channels::Mono,
            timestamp: 0,
            seq: 0,
            out_identity: id,
        }
    }

    #[target_test]
    fn packet_carries_the_media_position_of_its_frame() {
        let id = Identity(Ssrc(9), Slot(0));
        let (tx, mut rx) = net_out_channel(16);
        let encoder = OpusEncoder::voice_optimized().unwrap();
        let mut node = NetOutNode::new(id, tx, encoder, Channels::Mono);
        node.prepare(&AudioPrepareCtx {
            sample_rate: OPUS_SAMPLE_RATE as u32,
            channels: Channels::Mono,
            frame_samples: FRAME,
        });

        let mut pool = FramePool::new(4, FRAME);
        // Кадры 0, 1 и сразу 4: два кадра захвата выпали (сброс/пропуск), время при этом прошло.
        for position in [0u64, 960, 960 * 4] {
            let f = tone(&mut pool, id, position);
            node.process(&ctx(id), std::slice::from_ref(&f), &mut []);
        }

        let positions: Vec<u64> = std::iter::from_fn(|| rx.try_pop())
            .map(|p| p.media_position)
            .collect();
        assert_eq!(positions, [0, 960, 3840]);
    }

    #[target_test]
    fn packet_position_follows_the_frame_not_the_call_count() {
        let id = Identity(Ssrc(9), Slot(0));
        let (tx, mut rx) = net_out_channel(16);
        let encoder = OpusEncoder::voice_optimized().unwrap();
        let mut node = NetOutNode::new(id, tx, encoder, Channels::Mono);
        node.prepare(&AudioPrepareCtx {
            sample_rate: OPUS_SAMPLE_RATE as u32,
            channels: Channels::Mono,
            frame_samples: FRAME,
        });
        let mut pool = FramePool::new(4, FRAME);
        let f = tone(&mut pool, id, 48_000);
        for _ in 0..3 {
            node.process(&ctx(id), std::slice::from_ref(&f), &mut []);
        }
        // Три вызова с одним и тем же кадром: позиция берётся из кадра, а не накапливается узлом.
        let positions: Vec<u64> = std::iter::from_fn(|| rx.try_pop())
            .map(|p| p.media_position)
            .collect();
        assert_eq!(positions, [48_000, 48_000, 48_000]);
    }
}
