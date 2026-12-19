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
    pub timestamp: u32,
    pub seq: u32,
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
    seq: u32,
    timestamp: u32,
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
            seq: 0,
            timestamp: 0,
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
            timestamp: self.timestamp,
            seq: self.seq,
            len: 0,
            data: [0u8; OPUS_MAX_PACKET_SIZE],
        };

        let Ok(encoded_len) = self.encoder.encode(pcm, &mut pkt.data) else {
            return;
        };
        pkt.len = encoded_len;

        let ch = self.target_channels.as_usize().max(1);
        self.seq = self.seq.wrapping_add(1);
        self.timestamp = self.timestamp.wrapping_add((pcm.len() / ch) as u32);

        if self.tx.try_push(pkt).is_err() {
            self.dropped_packets = self.dropped_packets.saturating_add(1);
        }
    }
}
