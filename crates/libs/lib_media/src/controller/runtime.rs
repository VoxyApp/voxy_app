//! Внутренний RT-воркер `MediaController`: владеет `EngineRt`, `AudioRunner`,
//! `MediaClock`, `ParamReceiver` и жизненным циклом устройств `Mic`/`Speakers`.

use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll, Waker};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crossfire::{MAsyncRx, MAsyncTx, MTx, mpmc};
use lib_protocol::Identity;
use lib_thread::Priority;
use vibraudio::core::{AudioConfig, Channels};
use vibraudio::devices::{Mic, Speakers, ThreadConfig};
use vibraudio::ringbuffer::{Consumer, Producer, frame_ring_with};

use crate::clock::MediaClock;
use crate::engine::{
    AudioRunner, CaptureSource, EngineRt, FramePool, NodeId, ParamSender, PcmFrame, RunnerMetrics,
    TopicId, param_channel,
};
use crate::{Error, Result};

use super::devices::DeviceSelector;
use super::effects::ControllerNode;

pub(crate) fn block_on<F: Future>(f: F) -> F::Output {
    let mut cx = Context::from_waker(Waker::noop());
    let mut f = pin!(f);
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        thread::yield_now();
    }
}

pub(crate) fn selector_to_device_str(sel: &DeviceSelector) -> &str {
    match sel {
        DeviceSelector::Default => "default",
        DeviceSelector::ById(id) | DeviceSelector::ByName(id) => id.as_str(),
    }
}

pub(crate) struct ActiveMic {
    pub node_id: NodeId,
    pub topic: TopicId,
    pub rx: Consumer<f32>,
    pub capture: CaptureSource,
    #[allow(dead_code)]
    pub device: Mic<f32>,
}

pub(crate) struct DeviceSpeakers {
    pub node_id: NodeId,
    #[allow(dead_code)]
    pub device: Speakers<f32>,
}

pub(crate) enum RtCmd {
    AddMic(ActiveMic),
    ReplaceMic { node_id: NodeId, new_mic: ActiveMic },
    RemoveMic(NodeId),
    SetSpeakersDevice(DeviceSpeakers),
    RemoveSpeakersDevice(NodeId),
}

pub(crate) struct RtWorkerHandle {
    pub cmd_tx: MAsyncTx<mpmc::Array<RtCmd>>,
    pub param_tx: ParamSender,
    pub running: Arc<AtomicBool>,
    pub timer: Option<MediaClock>,
    pub thread: Option<JoinHandle<()>>,
}

impl RtWorkerHandle {
    pub(crate) fn send(&self, cmd: RtCmd) -> Result<()> {
        self.cmd_tx
            .try_send(cmd)
            .map_err(|e| Error::Controller(format!("RT command queue send failed: {e}")))
    }

    pub(crate) fn stop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        if let Some(timer) = self.timer.take() {
            timer.stop();
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

pub(crate) fn open_mic(
    node_id: NodeId,
    topic: TopicId,
    selector: &DeviceSelector,
    sample_rate: u32,
    channels: Channels,
    block_frames: usize,
    pool_slots: usize,
    frame_samples: usize,
    identity: Identity,
) -> Result<ActiveMic> {
    let ch = channels.as_usize();
    let audio_cfg = AudioConfig::new(sample_rate, channels, 10_000);
    let (tx, rx) = frame_ring_with::<f32>(block_frames * 16, ch, 0.0)
        .map_err(|e| Error::Controller(format!("mic ring error: {e:?}")))?;
    let mut mic = Mic::<f32>::new(audio_cfg)?;
    let dev_name = selector_to_device_str(selector);
    block_on(mic.start_on(dev_name, tx, ThreadConfig::default()))?;

    let capture = CaptureSource::new(
        FramePool::new(pool_slots, frame_samples),
        sample_rate,
        channels,
        identity,
    );

    Ok(ActiveMic {
        node_id,
        topic,
        rx,
        capture,
        device: mic,
    })
}

pub(crate) fn open_speakers_ring(
    node_id: NodeId,
    selector: &DeviceSelector,
    sample_rate: u32,
    channels: Channels,
    block_frames: usize,
) -> Result<(Producer<f32>, DeviceSpeakers)> {
    let ch = channels.as_usize();
    let audio_cfg = AudioConfig::new(sample_rate, channels, 10_000);
    let (tx, rx) = frame_ring_with::<f32>(block_frames * 16, ch, 0.0)
        .map_err(|e| Error::Controller(format!("speakers ring error: {e:?}")))?;
    let mut speakers = Speakers::<f32>::new(audio_cfg)?;
    let dev_name = selector_to_device_str(selector);
    block_on(speakers.start_on(dev_name, rx, ThreadConfig::default()))?;

    Ok((
        tx,
        DeviceSpeakers {
            node_id,
            device: speakers,
        },
    ))
}

pub(crate) fn spawn_rt_worker(
    mut rt: EngineRt<ControllerNode>,
    sample_rate: u32,
    channels: Channels,
    frame_samples: usize,
    pool_slots: usize,
    metrics: Option<Arc<RunnerMetrics>>,
    tick_ms: u64,
    queue_capacity: usize,
) -> RtWorkerHandle {
    let (cmd_tx, cmd_rx) = mpmc::bounded_async::<RtCmd>(queue_capacity.max(16));
    let (param_tx, param_rx) = param_channel(queue_capacity.max(32));
    let running = Arc::new(AtomicBool::new(true));
    let timer = MediaClock::new(Duration::from_millis(tick_ms.max(1)), Priority::Critical);

    let running_w = Arc::clone(&running);
    let waiter = timer.create_waiter();
    let ch = channels.as_usize();

    let thread = thread::Builder::new()
        .name("voxy-media-rt".into())
        .spawn(move || {
            let mut runner = AudioRunner::new(
                FramePool::new(pool_slots, frame_samples),
                sample_rate,
                channels,
                frame_samples,
                16,
                4,
            )
            .with_param_receiver(param_rx);
            if let Some(m) = metrics {
                runner = runner.with_metrics(m);
            }

            let mut mics: Vec<ActiveMic> = Vec::new();
            let mut speakers_devs: Vec<DeviceSpeakers> = Vec::new();
            let mut raw_in = vec![0.0_f32; frame_samples];
            let mut ext_inputs: Vec<(TopicId, PcmFrame)> = Vec::with_capacity(8);

            while running_w.load(Ordering::Relaxed) {
                if !waiter.wait_for_tick() {
                    break;
                }

                drain_cmds(&cmd_rx, &mut mics, &mut speakers_devs);

                ext_inputs.clear();
                for mic in &mut mics {
                    let popped = mic.rx.pop(&mut raw_in);
                    let samples = (popped * ch).min(frame_samples);
                    if samples < frame_samples {
                        raw_in[samples..].fill(0.0);
                    }
                    if let Some(frame) = mic.capture.capture_slice(&raw_in) {
                        ext_inputs.push((mic.topic, frame));
                    }
                }

                rt.tick(&mut runner, &ext_inputs);
            }
        })
        .expect("failed to spawn voxy-media-rt thread");

    RtWorkerHandle {
        cmd_tx,
        param_tx,
        running,
        timer: Some(timer),
        thread: Some(thread),
    }
}

fn drain_cmds(
    rx: &MAsyncRx<mpmc::Array<RtCmd>>,
    mics: &mut Vec<ActiveMic>,
    speakers_devs: &mut Vec<DeviceSpeakers>,
) {
    while let Ok(cmd) = rx.try_recv() {
        match cmd {
            RtCmd::AddMic(mic) => mics.push(mic),
            RtCmd::ReplaceMic { node_id, new_mic } => {
                if let Some(slot) = mics.iter_mut().find(|m| m.node_id == node_id) {
                    *slot = new_mic;
                } else {
                    mics.push(new_mic);
                }
            }
            RtCmd::RemoveMic(node_id) => mics.retain(|m| m.node_id != node_id),
            RtCmd::SetSpeakersDevice(dev) => {
                if let Some(slot) = speakers_devs.iter_mut().find(|s| s.node_id == dev.node_id) {
                    *slot = dev;
                } else {
                    speakers_devs.push(dev);
                }
            }
            RtCmd::RemoveSpeakersDevice(node_id) => {
                speakers_devs.retain(|s| s.node_id != node_id);
            }
        }
    }
}
