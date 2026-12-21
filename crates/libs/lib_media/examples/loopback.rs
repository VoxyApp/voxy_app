//! Сквозной пример через шину:
//! Mic (`vibraudio`) -> [TX AudioIoPipeline] -> `Bus` (`PublisherSender`) -> `BusReceiver` -> [RX AudioIoPipeline] -> Speakers (`vibraudio`)
//!
//! Запуск: `cargo run -p lib_media --example loopback`

#[cfg(target_arch = "wasm32")]
fn main() {
    panic!("Native audio bus example is not supported on wasm32");
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use lib_utils::thread;
    use lib_utils::time::Duration;
    use std::future::Future;
    use std::pin::pin;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::task::{Context, Poll, Waker};

    use lib_media::audio::{AudioFormat, AudioFrame};
    use lib_media::bus::{Bus, BusKind, OverflowPolicy};
    use lib_media::clock::MediaClock;
    use lib_media::engine::{
        AudioIoPipeline, AudioPcmKind, AudioProcessCtx, AudioRunner, CaptureSource, FramePool,
        Node, NodeSpec, ParamId, PcmFrame, PlaybackSink, PortSpec, RouteTable, TopicId,
        bus::NodeId, bus::Subscription,
    };
    use lib_protocol::{Identity, Slot, Ssrc, bytes::Bytes};
    use lib_thread::Priority;
    use rustc_hash::FxHashMap;
    use vibraudio::core::{AudioConfig, Channels};
    use vibraudio::devices::{Mic, Speakers, ThreadConfig};
    use vibraudio::ringbuffer::frame_ring_with;
    use vibraudio::{ChannelProfile, StreamDirection, default_device};

    #[derive(Debug, Clone)]
    struct AudioBusFrame(AudioFrame);

    impl BusKind for AudioBusFrame {
        const CHANNEL_CAPACITY: usize = 32;
        const COMMAND_CAPACITY: usize = 16;
        const THREAD_PRIORITY: Priority = Priority::Highest;
        const OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::DropNewest;
        type InnerCommand = ();
    }

    fn block_on<F: Future>(f: F) -> F::Output {
        let mut cx = Context::from_waker(Waker::noop());
        let mut f = pin!(f);
        loop {
            if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
                return v;
            }
            thread::yield_now();
        }
    }

    fn f32_slice_to_bytes(samples: &[f32]) -> Bytes {
        let mut raw = Vec::with_capacity(std::mem::size_of_val(samples));
        for &s in samples {
            raw.extend_from_slice(&s.to_ne_bytes());
        }
        Bytes::from(raw)
    }

    struct GainNode {
        gain: f32,
    }

    impl Node<AudioPcmKind> for GainNode {
        fn spec(&self) -> NodeSpec {
            NodeSpec {
                name: "gain",
                inputs: &[PortSpec::PCM_PLAIN],
                output: Some(PortSpec::PCM_PLAIN),
                latency_frames: 0,
            }
        }

        fn process(&mut self, _ctx: &AudioProcessCtx, inputs: &[PcmFrame], out: &mut [f32]) {
            if let Some(inp) = inputs.first() {
                let n = out.len().min(inp.samples.len());
                for (dst, &src) in out[..n].iter_mut().zip(inp.samples[..n].iter()) {
                    *dst = src * self.gain;
                }
                if n < out.len() {
                    out[n..].fill(0.0);
                }
            } else {
                out.fill(0.0);
            }
        }

        fn set_param(&mut self, _id: ParamId, value: f32) {
            self.gain = value;
        }
    }

    fn build_stage_pipeline(
        sample_rate: u32,
        channels: Channels,
        frame_samples: usize,
        initial_gain: f32,
        identity: Identity,
    ) -> Result<
        (
            RouteTable,
            FxHashMap<NodeId, GainNode>,
            AudioIoPipeline,
            CaptureSource,
            PlaybackSink,
            TopicId,
            TopicId,
        ),
        lib_media::Error,
    > {
        let cap_id = NodeId::from_u128(1);
        let gain_id = NodeId::from_u128(2);
        let t_cap = TopicId::from_u128(10);
        let t_out = TopicId::from_u128(20);

        let mut route = RouteTable::new();
        route.register_node_with_ports(cap_id, Some(t_cap), Some(PortSpec::PCM_PLAIN), &[]);
        route.register_node_with_ports(
            gain_id,
            Some(t_out),
            Some(PortSpec::PCM_PLAIN),
            &[PortSpec::PCM_PLAIN],
        );
        route.add_subscription(Subscription::audio(gain_id, t_cap));
        route.validate()?;

        let mut nodes: FxHashMap<NodeId, GainNode> = FxHashMap::default();
        nodes.insert(gain_id, GainNode { gain: initial_gain });

        let runner = AudioRunner::new(
            FramePool::new(8, frame_samples),
            sample_rate,
            channels,
            frame_samples,
            8,
            4,
        );
        let mut pipeline = AudioIoPipeline::new(runner, sample_rate, channels, frame_samples);
        pipeline.prepare_nodes(&mut nodes);

        let capture = CaptureSource::new(
            FramePool::new(8, frame_samples),
            sample_rate,
            channels,
            identity,
        );
        let playback = PlaybackSink::with_declick();

        Ok((route, nodes, pipeline, capture, playback, t_cap, t_out))
    }

    let dev_in = block_on(default_device(StreamDirection::Capture)).ok();
    let sample_rate = dev_in
        .as_ref()
        .map(|d| d.native.sample_rate)
        .filter(|&sr| sr > 0)
        .unwrap_or(48_000);
    let channels = dev_in
        .as_ref()
        .map(|d| d.preferred_channels(ChannelProfile::Voice))
        .unwrap_or(Channels::Mono);

    let ch = channels.as_usize();
    // 20 ms при 48 kHz = 960 кадров (в сэмплах f32: 960 * ch).
    let block_frames: usize = ((sample_rate as usize) / 50).max(64);
    let frame_samples = block_frames * ch;
    let config = AudioConfig::new(sample_rate, channels, 10_000);

    let bus = Bus::<AudioBusFrame>::spawn();
    let timer = MediaClock::new(Duration::from_millis(20), Priority::Critical);

    let tx_pub_id = Identity(Ssrc(1001), Slot(0));
    let rx_sub_id = Identity(Ssrc(2001), Slot(0));

    let bus_tx = bus.add_publisher(tx_pub_id)?;
    let bus_rx = bus.add_subscriber(tx_pub_id, rx_sub_id)?;

    let (mic_tx, mut mic_rx) = frame_ring_with::<f32>(block_frames * 16, ch, 0.0)?;
    let (mut spk_tx, spk_rx) = frame_ring_with::<f32>(block_frames * 16, ch, 0.0)?;

    let (mut tx_route, mut tx_nodes, mut tx_pipeline, mut tx_cap, mut tx_pb, tx_t_cap, tx_t_out) =
        build_stage_pipeline(sample_rate, channels, frame_samples, 1.0, tx_pub_id)?;
    let (mut rx_route, mut rx_nodes, mut rx_pipeline, mut rx_cap, mut rx_pb, rx_t_cap, rx_t_out) =
        build_stage_pipeline(sample_rate, channels, frame_samples, 1.0, rx_sub_id)?;

    let thread_cfg = ThreadConfig::default();
    let mut speakers = Speakers::<f32>::new(config)?;
    let spk_info = block_on(speakers.start(spk_rx, thread_cfg))?;
    let mut mic = Mic::<f32>::new(config)?;
    let mic_info = block_on(mic.start(mic_tx, thread_cfg))?;

    println!(
        "Mic: {} Hz, {:?} | Speakers: {} Hz, {:?} | block={} frames ({} samples)",
        mic_info.sample_rate,
        mic_info.channels,
        spk_info.sample_rate,
        spk_info.channels,
        block_frames,
        frame_samples,
    );

    let running = Arc::new(AtomicBool::new(true));

    // TX: Mic -> tx_pipeline -> Bus (PublisherSender::try_publish).
    let running_tx = Arc::clone(&running);
    let waiter_tx = timer.create_waiter();
    let tx_thread = thread::spawn(move || {
        let mut raw_in = vec![0.0f32; frame_samples];
        let mut processed = vec![0.0f32; frame_samples];
        let mut seq = 0u32;
        let mut timestamp = 0u64;
        let mut published_ok = 0u64;

        while running_tx.load(Ordering::Relaxed) {
            if !waiter_tx.wait_for_tick() {
                break;
            }

            let popped = mic_rx.pop(&mut raw_in);
            let samples = (popped * ch).min(frame_samples);
            if samples < frame_samples {
                raw_in[samples..].fill(0.0);
            }

            tx_pipeline.step_slice(
                &tx_route,
                &mut tx_nodes,
                tx_t_cap,
                &mut tx_cap,
                &raw_in,
                tx_t_out,
                &mut tx_pb,
                &mut processed,
            );

            let frame = AudioFrame {
                samples: f32_slice_to_bytes(&processed),
                sample_rate: sample_rate as usize,
                channels,
                timestamp,
                seq,
                typ: AudioFormat::F32,
                identity: tx_pub_id,
            };

            if bus_tx.try_publish(AudioBusFrame(frame)).is_ok() {
                published_ok += 1;
            }

            seq = seq.wrapping_add(1);
            timestamp = timestamp.wrapping_add(block_frames as u64);
        }

        published_ok
    });

    // RX: Bus (BusReceiver::try_recv) -> rx_pipeline -> Speakers.
    let running_rx = Arc::clone(&running);
    let waiter_rx = timer.create_waiter();
    let rx_thread = thread::spawn(move || {
        let mut rx_in = vec![0.0f32; frame_samples];
        let mut rx_out = vec![0.0f32; frame_samples];
        let mut received_ok = 0u64;

        while running_rx.load(Ordering::Relaxed) {
            if !waiter_rx.wait_for_tick() {
                break;
            }

            if let Ok(AudioBusFrame(frame)) = bus_rx.try_recv() {
                received_ok += 1;
                let written = frame.write_f32_into(&mut rx_in);
                if written < frame_samples {
                    rx_in[written..].fill(0.0);
                }
            } else {
                rx_in.fill(0.0);
            }

            rx_pipeline.step_slice(
                &rx_route,
                &mut rx_nodes,
                rx_t_cap,
                &mut rx_cap,
                &rx_in,
                rx_t_out,
                &mut rx_pb,
                &mut rx_out,
            );

            let mut pushed = 0usize;
            while pushed < block_frames && running_rx.load(Ordering::Relaxed) {
                let n = spk_tx.push(&rx_out[pushed * ch..]);
                if n == 0 {
                    break;
                }
                pushed += n;
            }
        }

        (received_ok, rx_pb.rendered_frames(), rx_pb.underruns())
    });

    println!("Loopback через Bus запущен. Нажми Enter для остановки...");
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;

    timer.stop();
    running.store(false, Ordering::Relaxed);
    let published_ok = tx_thread.join().unwrap_or(0);
    let (received_ok, rendered, underruns) = rx_thread.join().unwrap_or((0, 0, 0));

    mic.stop();
    speakers.stop();
    bus.shutdown();

    println!(
        "Остановлено: tx_published={published_ok}, rx_received={received_ok}, rendered={rendered}, underruns={underruns}, stats={:?}",
        speakers.stats()
    );
    Ok(())
}
