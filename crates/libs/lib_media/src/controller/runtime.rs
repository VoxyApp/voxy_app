//! Внутренний RT-воркер `MediaController`: владеет `EngineRt`, `AudioRunner`,
//! `MediaClock`, `ParamReceiver` и жизненным циклом устройств `Mic`/`Speakers`.

use crossfire::{MAsyncRx, MAsyncTx, mpmc};
use lib_protocol::Identity;
use lib_thread::Priority;
use lib_utils::thread;
use lib_utils::thread::JoinHandle;
use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll, Waker};
use std::time::Duration;
use vibraudio::core::{AudioConfig, Channels};
use vibraudio::devices::{Mic, Speakers, ThreadConfig};
use vibraudio::ringbuffer::{Consumer, Producer, frame_ring_with};

use crate::clock::MediaClock;
use crate::engine::spsc::{self, Rx, Tx};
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

/// Устройства, отданные RT-потоком обратно на control: их `Drop` останавливает аудио-поток
/// устройства (`join`), чего нельзя делать внутри RT-тика.
pub(crate) enum DeviceGarbage {
    Mic(ActiveMic),
    Speakers(DeviceSpeakers),
}

/// Сколько блоков захвата разрешено копить в кольце сверх текущего. Всё, что накопилось
/// сверх этого, — самое старое — выбрасывается, чтобы задержка микрофона была ограничена
/// (часы устройства и таймер тика неизбежно расходятся).
const MAX_CAPTURE_BACKLOG_BLOCKS: usize = 2;

/// Итог попытки забрать блок захвата.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CaptureTake {
    /// Блок получен; `dropped_frames` — сколько старых кадров выброшено ради ограничения задержки.
    Block { dropped_frames: usize },
    /// Полного блока ещё нет: тик пропускается без вставки тишины в тракт.
    Underrun,
}

/// Забирает ровно один блок (`out.len() / ch` кадров) из кольца захвата.
pub(crate) fn take_capture_block(
    rx: &mut Consumer<f32>,
    out: &mut [f32],
    ch: usize,
) -> CaptureTake {
    let need = out.len() / ch.max(1);
    if need == 0 {
        return CaptureTake::Underrun;
    }
    let avail = rx.available_frames();
    if avail < need {
        return CaptureTake::Underrun;
    }
    let keep = need * MAX_CAPTURE_BACKLOG_BLOCKS;
    let dropped_frames = avail.saturating_sub(keep);
    if dropped_frames > 0 {
        rx.consume(dropped_frames);
    }
    let got = rx.pop(out);
    debug_assert_eq!(got, need);
    CaptureTake::Block { dropped_frames }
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
    #[cfg(not(target_arch = "wasm32"))]
    pub thread: Option<JoinHandle<()>>,
    #[cfg(target_arch = "wasm32")]
    pub thread: Option<lib_utils::runtime::tokio::task::JoinHandle<()>>,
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
            #[cfg(not(target_arch = "wasm32"))]
            let _ = handle.join();

            #[cfg(target_arch = "wasm32")]
            let _ = handle.abort();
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
    // 4 блока (80 мс): запас на джиттер планировщика; сверх этого задержку режет `take_capture_block`.
    let (tx, rx) = frame_ring_with::<f32>(block_frames * 4, ch, 0.0)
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
) -> (RtWorkerHandle, Rx<DeviceGarbage>) {
    let (mut garbage_tx, garbage_rx) = spsc::channel::<DeviceGarbage>(queue_capacity.max(16));
    let (cmd_tx, cmd_rx) = mpmc::bounded_async::<RtCmd>(queue_capacity.max(16));
    let (param_tx, param_rx) = param_channel(queue_capacity.max(32));
    let running = Arc::new(AtomicBool::new(true));
    let timer = MediaClock::new(Duration::from_millis(tick_ms.max(1)), Priority::Critical);

    let running_w = Arc::clone(&running);
    let waiter = timer.create_waiter();
    let ch = channels.as_usize();

    let thread = spawn_thread(
        rt,
        sample_rate,
        channels,
        frame_samples,
        pool_slots,
        metrics,
        garbage_tx,
        cmd_rx,
        param_rx,
        running_w,
        waiter,
        ch,
    );

    (
        RtWorkerHandle {
            cmd_tx,
            param_tx,
            running,
            timer: Some(timer),
            thread: Some(thread),
        },
        garbage_rx,
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn spawn_thread(
    mut rt: EngineRt<ControllerNode>,
    sample_rate: u32,
    channels: Channels,
    frame_samples: usize,
    pool_slots: usize,
    metrics: Option<Arc<RunnerMetrics>>,
    mut garbage_tx: Tx<DeviceGarbage>,
    cmd_rx: MAsyncRx<mpmc::Array<RtCmd>>,
    param_rx: crate::engine::ParamReceiver,
    running_w: Arc<AtomicBool>,
    waiter: crate::clock::ClockWaiter,
    ch: usize,
) -> JoinHandle<()> {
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

                drain_cmds(&cmd_rx, &mut mics, &mut speakers_devs, &mut garbage_tx);

                ext_inputs.clear();
                for mic in &mut mics {
                    if let CaptureTake::Block { dropped_frames } =
                        take_capture_block(&mut mic.rx, &mut raw_in, ch)
                    {
                        // Сброшенный хвост реально прошёл во времени: позиция в медиапотоке
                        // (а значит, и RTP-таймстамп) должна его учесть.
                        mic.capture.skip_frames(dropped_frames as u64);
                        if let Some(frame) = mic.capture.capture_slice(&raw_in) {
                            ext_inputs.push((mic.topic, frame));
                        }
                    }
                }

                rt.tick(&mut runner, &ext_inputs);
            }
        })
        .expect("failed to spawn voxy-media-rt thread");
    thread
}

#[cfg(target_arch = "wasm32")]
fn spawn_thread(
    mut rt: EngineRt<ControllerNode>,
    sample_rate: u32,
    channels: Channels,
    frame_samples: usize,
    pool_slots: usize,
    metrics: Option<Arc<RunnerMetrics>>,
    mut garbage_tx: Tx<DeviceGarbage>,
    cmd_rx: MAsyncRx<mpmc::Array<RtCmd>>,
    param_rx: crate::engine::ParamReceiver,
    running_w: Arc<AtomicBool>,
    waiter: crate::clock::ClockWaiter,
    ch: usize,
) -> lib_utils::runtime::tokio::task::JoinHandle<()> {
    use lib_utils::runtime::tokio;

    let thread = tokio::task::spawn(async move {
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
            if !waiter.wait_for_tick_async().await {
                break;
            }

            drain_cmds(&cmd_rx, &mut mics, &mut speakers_devs, &mut garbage_tx);

            ext_inputs.clear();
            for mic in &mut mics {
                if let CaptureTake::Block { .. } = take_capture_block(&mut mic.rx, &mut raw_in, ch)
                    && let Some(frame) = mic.capture.capture_slice(&raw_in)
                {
                    ext_inputs.push((mic.topic, frame));
                }
            }

            rt.tick(&mut runner, &ext_inputs);
        }
    });

    thread
}

/// Применяет команды control-потока. Заменённые и удалённые устройства не дропаются здесь,
/// а возвращаются на control через `garbage` (при переполнении — аварийный дроп на месте).
pub(crate) fn drain_cmds(
    rx: &MAsyncRx<mpmc::Array<RtCmd>>,
    mics: &mut Vec<ActiveMic>,
    speakers_devs: &mut Vec<DeviceSpeakers>,
    garbage: &mut Tx<DeviceGarbage>,
) {
    fn retire(garbage: &mut Tx<DeviceGarbage>, g: DeviceGarbage) {
        if let Err(g) = garbage.try_push(g) {
            drop(g);
        }
    }

    while let Ok(cmd) = rx.try_recv() {
        match cmd {
            RtCmd::AddMic(mic) => mics.push(mic),
            RtCmd::ReplaceMic { node_id, new_mic } => {
                if let Some(slot) = mics.iter_mut().find(|m| m.node_id == node_id) {
                    let old = std::mem::replace(slot, new_mic);
                    retire(garbage, DeviceGarbage::Mic(old));
                } else {
                    mics.push(new_mic);
                }
            }
            RtCmd::RemoveMic(node_id) => {
                if let Some(pos) = mics.iter().position(|m| m.node_id == node_id) {
                    retire(garbage, DeviceGarbage::Mic(mics.swap_remove(pos)));
                }
            }
            RtCmd::SetSpeakersDevice(dev) => {
                if let Some(slot) = speakers_devs.iter_mut().find(|s| s.node_id == dev.node_id) {
                    let old = std::mem::replace(slot, dev);
                    retire(garbage, DeviceGarbage::Speakers(old));
                } else {
                    speakers_devs.push(dev);
                }
            }
            RtCmd::RemoveSpeakersDevice(node_id) => {
                if let Some(pos) = speakers_devs.iter().position(|s| s.node_id == node_id) {
                    retire(
                        garbage,
                        DeviceGarbage::Speakers(speakers_devs.swap_remove(pos)),
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_utils::test::target_test;
    use vibraudio::ringbuffer::frame_ring_with;

    fn ring(frames: usize) -> (Producer<f32>, Consumer<f32>) {
        frame_ring_with::<f32>(frames, 1, 0.0).unwrap()
    }

    #[target_test]
    fn underrun_skips_the_tick_instead_of_inserting_silence() {
        let (mut tx, mut rx) = ring(4096);
        let mut out = vec![0.0f32; 960];
        tx.push(&vec![0.5f32; 500]);
        assert_eq!(
            take_capture_block(&mut rx, &mut out, 1),
            CaptureTake::Underrun
        );
        // частичные данные не потеряны и ждут следующего тика
        assert_eq!(rx.available_frames(), 500);
        tx.push(&vec![0.5f32; 460]);
        assert_eq!(
            take_capture_block(&mut rx, &mut out, 1),
            CaptureTake::Block { dropped_frames: 0 }
        );
    }

    #[target_test]
    fn backlog_is_bounded_so_latency_cannot_creep_up() {
        let (mut tx, mut rx) = ring(8192);
        let mut out = vec![0.0f32; 960];
        // Захват быстрее таймера на 1000 ppm (экстремально): 10 минут виртуального времени.
        let ticks = 600 * 50;
        let mut carry = 0.0f64;
        let mut max_backlog = 0usize;
        let mut dropped_total = 0usize;
        for t in 0..ticks {
            carry += 960.0 * 1.001;
            let produce = carry as usize;
            carry -= produce as f64;
            tx.push(&vec![t as f32; produce]);
            if let CaptureTake::Block { dropped_frames } = take_capture_block(&mut rx, &mut out, 1)
            {
                dropped_total += dropped_frames;
            }
            max_backlog = max_backlog.max(rx.available_frames());
        }
        assert!(
            max_backlog <= 960 * 2,
            "накопленная задержка должна быть ограничена двумя блоками, было {max_backlog}"
        );
        // Лишнее выбрасывается редко (≈ раз в секунды), а не постоянно.
        assert!(
            dropped_total > 0 && dropped_total < 960 * 600,
            "{dropped_total}"
        );
    }

    #[target_test]
    fn slower_capture_just_skips_ticks_without_growing_anything() {
        let (mut tx, mut rx) = ring(8192);
        let mut out = vec![0.0f32; 960];
        let mut taken = 0usize;
        let mut carry = 0.0f64;
        for _ in 0..5000 {
            carry += 960.0 * 0.999;
            let n = carry as usize;
            carry -= n as f64;
            tx.push(&vec![0.1f32; n]);
            if let CaptureTake::Block { .. } = take_capture_block(&mut rx, &mut out, 1) {
                taken += 1;
            }
        }
        assert!(taken >= 4990 && taken <= 5000, "{taken}");
        assert!(rx.available_frames() < 960);
    }

    fn fake_mic(id: NodeId) -> ActiveMic {
        let (_tx, rx) = ring(64);
        ActiveMic {
            node_id: id,
            topic: TopicId::from_u128(1),
            rx,
            capture: CaptureSource::new(
                FramePool::new(2, 960),
                48_000,
                Channels::Mono,
                Identity::default(),
            ),
            device: Mic::<f32>::new(AudioConfig::new(48_000, Channels::Mono, 10_000)).unwrap(),
        }
    }

    #[target_test]
    fn replaced_and_removed_devices_go_back_to_control_not_dropped_on_rt() {
        let (cmd_tx, cmd_rx) = mpmc::bounded_async::<RtCmd>(16);
        let (mut garbage_tx, mut garbage_rx) = spsc::channel::<DeviceGarbage>(16);
        let mut mics = Vec::new();
        let mut spk = Vec::new();
        let id = NodeId::from_u128(7);

        cmd_tx.try_send(RtCmd::AddMic(fake_mic(id))).ok().unwrap();
        drain_cmds(&cmd_rx, &mut mics, &mut spk, &mut garbage_tx);
        assert_eq!(mics.len(), 1);
        assert!(garbage_rx.try_pop().is_none());

        cmd_tx
            .try_send(RtCmd::ReplaceMic {
                node_id: id,
                new_mic: fake_mic(id),
            })
            .ok()
            .unwrap();
        drain_cmds(&cmd_rx, &mut mics, &mut spk, &mut garbage_tx);
        assert_eq!(mics.len(), 1);
        assert!(matches!(garbage_rx.try_pop(), Some(DeviceGarbage::Mic(_))));

        cmd_tx.try_send(RtCmd::RemoveMic(id)).ok().unwrap();
        drain_cmds(&cmd_rx, &mut mics, &mut spk, &mut garbage_tx);
        assert!(mics.is_empty());
        assert!(matches!(garbage_rx.try_pop(), Some(DeviceGarbage::Mic(_))));
        assert!(garbage_rx.try_pop().is_none());
    }
}
