//! Связка control-потока (`Engine`) и RT-потока (`EngineRt`) без блокировок и аллокаций на RT.
//!
//! * Control-поток редактирует граф через `Engine::draft`/`apply_draft`. При разделённом режиме
//!   (`EngineBuilder::build_split`) узлы и новая таблица маршрутов отправляются в RT-поток
//!   по SPSC-очереди **одним упорядоченным пакетом**: `Add*` -> `SetRoute` -> `Remove*`.
//! * RT-поток владеет узлами и применяет накопившиеся сообщения в начале каждого тика
//!   ([`EngineRt::sync`]), поэтому видит граф только в согласованном состоянии.
//! * Всё, что нужно освободить (удалённые узлы, прежняя таблица маршрутов), возвращается
//!   по обратной очереди и дропается на control-потоке ([`Engine::collect_garbage`]): `Drop`
//!   пользовательских узлов и деаллокации не происходят на RT.

use std::sync::Arc;

use rustc_hash::FxHashMap;

use super::bus::{NodeId, TopicId};
use super::frame::PcmFrame;
use super::kind::AudioPcmKind;
use super::node::Node;
use super::route::RouteTable;
use super::runner::AudioRunner;
use super::spsc::{Rx, Tx};

/// Сообщение control -> RT.
pub(crate) enum RtMsg<N> {
    Add(NodeId, N),
    Remove(NodeId),
    SetRoute(Arc<RouteTable>),
}

/// Мусор RT -> control.
pub(crate) enum Garbage<N> {
    Node(N),
    Route(Arc<RouteTable>),
}

/// Сторона control-потока: канал в RT и приёмник мусора.
pub(crate) struct RtLink<N> {
    pub(crate) tx: Tx<RtMsg<N>>,
    pub(crate) garbage_rx: Rx<Garbage<N>>,
}

impl<N> RtLink<N> {
    /// Дропает всё, что вернул RT-поток.
    pub(crate) fn collect_garbage(&mut self) -> usize {
        let mut n = 0;
        while let Some(g) = self.garbage_rx.try_pop() {
            drop(g);
            n += 1;
        }
        n
    }
}

/// Сторона RT-потока: владелец узлов и текущей таблицы маршрутов.
pub struct EngineRt<N: Node<AudioPcmKind>> {
    route: Arc<RouteTable>,
    nodes: FxHashMap<NodeId, N>,
    inbox: Rx<RtMsg<N>>,
    garbage: Tx<Garbage<N>>,
    garbage_overflow: usize,
}

impl<N: Node<AudioPcmKind>> EngineRt<N> {
    pub(crate) fn new(inbox: Rx<RtMsg<N>>, garbage: Tx<Garbage<N>>, max_nodes: usize) -> Self {
        Self {
            route: Arc::new(RouteTable::new()),
            nodes: FxHashMap::with_capacity_and_hasher(max_nodes, Default::default()),
            inbox,
            garbage,
            garbage_overflow: 0,
        }
    }

    /// Применяет накопившиеся правки графа. Возвращает число обработанных сообщений.
    ///
    /// Не аллоцирует, пока число узлов не превышает `max_nodes`, заданное при создании.
    pub fn sync(&mut self) -> usize {
        let mut applied = 0;
        while let Some(msg) = self.inbox.try_pop() {
            match msg {
                RtMsg::Add(id, node) => {
                    if let Some(old) = self.nodes.insert(id, node) {
                        self.retire(Garbage::Node(old));
                    }
                }
                RtMsg::Remove(id) => {
                    if let Some(old) = self.nodes.remove(&id) {
                        self.retire(Garbage::Node(old));
                    }
                }
                RtMsg::SetRoute(route) => {
                    let old = std::mem::replace(&mut self.route, route);
                    self.retire(Garbage::Route(old));
                }
            }
            applied += 1;
        }
        applied
    }

    /// Отправляет мусор на control-поток; при переполнении обратной очереди дропает на месте
    /// (редкий аварийный путь, учитывается в [`Self::garbage_overflow`]).
    fn retire(&mut self, g: Garbage<N>) {
        if let Err(g) = self.garbage.try_push(g) {
            self.garbage_overflow = self.garbage_overflow.saturating_add(1);
            drop(g);
        }
    }

    /// Один тик: применяет правки графа и исполняет узлы.
    pub fn tick(&mut self, runner: &mut AudioRunner, external_inputs: &[(TopicId, PcmFrame)]) {
        self.sync();
        runner.tick(&self.route, &mut self.nodes, external_inputs);
    }

    /// Текущая таблица маршрутов RT-потока.
    #[inline]
    pub fn route(&self) -> &RouteTable {
        &self.route
    }

    /// Количество узлов, которыми сейчас владеет RT-поток.
    #[inline]
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Мутабельный доступ к узлу (например, для чтения метрик в тестах).
    #[inline]
    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut N> {
        self.nodes.get_mut(&id)
    }

    /// Сколько раз мусор пришлось дропнуть на RT из-за переполнения обратной очереди.
    #[inline]
    pub fn garbage_overflow(&self) -> usize {
        self.garbage_overflow
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::node::{AudioProcessCtx, NodeSpec};
    use crate::engine::route::PortSpec;
    use crate::engine::{AudioEngine, FramePool, SchemaError};
    use lib_protocol::Identity;
    use lib_utils::alloc::tracker::measure_allocs;
    use lib_utils::test::target_test;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::thread::ThreadId;
    use vibraudio::core::Channels;

    const FRAME: usize = 64;

    /// Запоминает поток, в котором был дропнут узел.
    struct Probe {
        log: Arc<Mutex<Vec<ThreadId>>>,
        dropped: Arc<AtomicUsize>,
    }

    impl Drop for Probe {
        fn drop(&mut self) {
            self.log.lock().unwrap().push(std::thread::current().id());
            self.dropped.fetch_add(1, Ordering::SeqCst);
        }
    }

    enum TestNode {
        Gain { factor: f32, _probe: Option<Probe> },
        Sink { last: f32 },
    }

    impl Node<AudioPcmKind> for TestNode {
        fn spec(&self) -> NodeSpec {
            match self {
                TestNode::Gain { .. } => NodeSpec {
                    name: "gain",
                    inputs: &[PortSpec::PCM_PLAIN],
                    output: Some(PortSpec::PCM_PLAIN),
                    latency_frames: 0,
                },
                TestNode::Sink { .. } => NodeSpec {
                    name: "sink",
                    inputs: &[PortSpec::PCM_PLAIN],
                    output: None,
                    latency_frames: 0,
                },
            }
        }

        fn process(&mut self, _ctx: &AudioProcessCtx, inputs: &[PcmFrame], out: &mut [f32]) {
            match self {
                TestNode::Gain { factor, .. } => {
                    for (i, o) in out.iter_mut().enumerate() {
                        *o = inputs.first().map_or(0.0, |f| f.samples[i] * *factor);
                    }
                }
                TestNode::Sink { last } => {
                    *last = inputs.first().map_or(0.0, |f| f.samples[0]);
                }
            }
        }
    }

    fn gain(factor: f32) -> TestNode {
        TestNode::Gain {
            factor,
            _probe: None,
        }
    }

    fn probed_gain(
        factor: f32,
        log: &Arc<Mutex<Vec<ThreadId>>>,
        dropped: &Arc<AtomicUsize>,
    ) -> TestNode {
        TestNode::Gain {
            factor,
            _probe: Some(Probe {
                log: Arc::clone(log),
                dropped: Arc::clone(dropped),
            }),
        }
    }

    fn builder() -> crate::engine::EngineBuilder<AudioPcmKind, TestNode> {
        AudioEngine::<TestNode>::builder()
            .frame_samples(FRAME)
            .channels(Channels::Mono)
            .pool_slots(16)
    }

    fn new_runner() -> AudioRunner {
        AudioRunner::new(
            FramePool::new(16, FRAME),
            48_000,
            Channels::Mono,
            FRAME,
            16,
            8,
        )
    }

    fn ext_frame(pool: &mut FramePool, v: f32) -> PcmFrame {
        pool.produce_frame(FRAME, 48_000, Channels::Mono, Identity::default(), |b| {
            b.fill(v)
        })
        .unwrap()
    }

    const SRC: NodeId = NodeId::from_u128(1);
    const GAIN: NodeId = NodeId::from_u128(2);
    const SINK: NodeId = NodeId::from_u128(3);
    const T_SRC: TopicId = TopicId::from_u128(10);
    const T_GAIN: TopicId = TopicId::from_u128(20);

    fn chain(
        engine: &AudioEngine<TestNode>,
        factor: f32,
    ) -> crate::engine::DraftGraph<AudioPcmKind, TestNode> {
        let mut d = engine.draft();
        d.add_external_source(SRC, T_SRC, PortSpec::PCM_PLAIN)
            .add_node(GAIN, gain(factor), Some(T_GAIN))
            .add_node(SINK, TestNode::Sink { last: 0.0 }, None)
            .subscribe(GAIN, T_SRC)
            .subscribe(SINK, T_GAIN);
        d
    }

    #[target_test]
    fn nodes_and_route_reach_rt_in_one_consistent_step() {
        let (mut engine, mut rt) = builder().build_split(16, 8);
        engine.apply_draft(chain(&engine, 2.0)).unwrap();
        assert_eq!(
            engine.node_count(),
            0,
            "в разделённом режиме узлы живут в RT"
        );
        assert_eq!(rt.node_count(), 0, "до sync RT ничего не видел");

        let mut runner = new_runner();
        let mut input = FramePool::new(2, FRAME);
        rt.tick(&mut runner, &[(T_SRC, ext_frame(&mut input, 0.25))]);

        assert_eq!(rt.node_count(), 2);
        assert_eq!(runner.frame(rt.route(), T_GAIN).unwrap().samples[0], 0.5);
        match rt.node_mut(SINK).unwrap() {
            TestNode::Sink { last } => assert_eq!(*last, 0.5),
            _ => unreachable!(),
        }
    }

    #[target_test]
    fn removed_nodes_are_dropped_on_the_control_thread_only() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let dropped = Arc::new(AtomicUsize::new(0));
        let (mut engine, mut rt) = builder().build_split(16, 8);

        let mut d = engine.draft();
        d.add_external_source(SRC, T_SRC, PortSpec::PCM_PLAIN)
            .add_node(GAIN, probed_gain(1.0, &log, &dropped), Some(T_GAIN))
            .subscribe(GAIN, T_SRC);
        engine.apply_draft(d).unwrap();

        let control = std::thread::current().id();
        let rt_thread = std::thread::spawn(move || {
            rt.sync();
            (rt, std::thread::current().id())
        });
        let (mut rt, rt_id) = rt_thread.join().unwrap();
        assert_ne!(control, rt_id);
        assert_eq!(rt.node_count(), 1);

        let mut rm = engine.draft();
        rm.remove_node(GAIN);
        engine.apply_draft(rm).unwrap();

        // RT-поток применяет удаление в другом потоке.
        let rt_thread = std::thread::spawn(move || {
            rt.sync();
            (rt, std::thread::current().id())
        });
        let (rt, rt_id) = rt_thread.join().unwrap();
        assert_eq!(rt.node_count(), 0);
        assert_eq!(
            dropped.load(Ordering::SeqCst),
            0,
            "RT не должен дропать узел"
        );

        engine.collect_garbage();
        assert_eq!(dropped.load(Ordering::SeqCst), 1);
        let ids = log.lock().unwrap().clone();
        assert_eq!(ids, vec![control]);
        assert!(!ids.contains(&rt_id));
        assert_eq!(rt.garbage_overflow(), 0);
    }

    #[target_test]
    fn full_queue_rejects_commit_without_touching_the_working_graph() {
        let (mut engine, mut rt) = builder().build_split(2, 8);

        // нужно 3 (add gain, add sink, route) + ... > 2 слотов
        let errs = engine.apply_draft(chain(&engine, 1.0)).unwrap_err();
        assert!(matches!(
            errs.0.first(),
            Some(SchemaError::CommitQueueFull { needed, free }) if *needed > *free
        ));
        assert!(
            engine.route_snapshot().topic_of.is_empty(),
            "рабочая схема не тронута"
        );

        // маленькая правка помещается
        let mut d = engine.draft();
        d.add_external_source(SRC, T_SRC, PortSpec::PCM_PLAIN);
        engine.apply_draft(d).unwrap();
        rt.sync();
        assert!(rt.route().topic_of.contains_key(&SRC));
    }

    #[target_test]
    fn steady_state_rt_tick_is_allocation_free() {
        let (mut engine, mut rt) = builder().build_split(16, 8);
        engine.apply_draft(chain(&engine, 2.0)).unwrap();

        let mut runner = new_runner();
        let mut input = FramePool::new(2, FRAME);
        rt.tick(&mut runner, &[(T_SRC, ext_frame(&mut input, 0.1))]); // прогрев

        let (count, bytes) = measure_allocs(|| {
            for _ in 0..1_000 {
                let f = ext_frame(&mut input, 0.1);
                rt.tick(&mut runner, &[(T_SRC, f)]);
            }
        });
        assert_eq!((count, bytes), (0, 0));
    }

    /// Применяет правку, повторяя попытку, пока очередь к RT занята. Не ждёт вечно: если RT
    /// перестал разбирать очередь (например, паникой), тест падает с понятным сообщением.
    fn apply_retry(
        engine: &mut AudioEngine<TestNode>,
        build: impl Fn(&AudioEngine<TestNode>) -> crate::engine::DraftGraph<AudioPcmKind, TestNode>,
    ) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            match engine.apply_draft(build(engine)) {
                Ok(_) => return,
                Err(e) if matches!(e.0.first(), Some(SchemaError::CommitQueueFull { .. })) => {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "RT-поток не разбирает очередь коммитов (завис или упал)"
                    );
                    std::thread::yield_now();
                }
                Err(e) => panic!("unexpected schema error: {e}"),
            }
        }
    }

    #[target_test]
    fn live_edits_while_rt_ticks_keep_working_and_release_everything_on_control() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let dropped = Arc::new(AtomicUsize::new(0));
        let created = AtomicUsize::new(0);
        let (mut engine, mut rt) = builder().build_split(64, 64);

        let mut base = engine.draft();
        base.add_external_source(SRC, T_SRC, PortSpec::PCM_PLAIN);
        engine.apply_draft(base).unwrap();

        let stop = Arc::new(AtomicBool::new(false));
        let ticks = Arc::new(AtomicUsize::new(0));
        let (st, tk) = (Arc::clone(&stop), Arc::clone(&ticks));
        let rt_thread = std::thread::spawn(move || {
            let mut runner = new_runner();
            let mut input = FramePool::new(4, FRAME);
            while !st.load(Ordering::Acquire) {
                // Без `unwrap`: RT-поток не должен паниковать (иначе очередь перестанет разбираться).
                if let Some(f) =
                    input.produce_frame(FRAME, 48_000, Channels::Mono, Identity::default(), |b| {
                        b.fill(0.5)
                    })
                {
                    rt.tick(&mut runner, &[(T_SRC, f)]);
                    tk.fetch_add(1, Ordering::Relaxed);
                }
                std::thread::yield_now();
            }
            rt
        });

        for i in 0..200u128 {
            let id = NodeId::from_u128(1000 + i);
            let topic = TopicId::from_u128(2000 + i);
            apply_retry(&mut engine, |e| {
                created.fetch_add(1, Ordering::SeqCst);
                let mut d = e.draft();
                d.add_node(id, probed_gain(1.0, &log, &dropped), Some(topic))
                    .subscribe(id, T_SRC);
                d
            });
            apply_retry(&mut engine, |e| {
                let mut d = e.draft();
                d.remove_node(id);
                d
            });
        }

        stop.store(true, Ordering::Release);
        let mut rt = rt_thread.join().expect("RT-поток не должен паниковать");
        rt.sync();
        engine.collect_garbage();

        assert!(ticks.load(Ordering::Relaxed) > 0);
        assert_eq!(rt.node_count(), 0);
        assert_eq!(rt.garbage_overflow(), 0);
        let control = std::thread::current().id();
        let ids = log.lock().unwrap();
        assert!(
            ids.iter().all(|t| *t == control),
            "узлы дропались вне control-потока"
        );
        // Каждый созданный узел (включая отброшенные неудачными попытками) освобождён ровно один раз.
        assert_eq!(
            dropped.load(Ordering::SeqCst),
            created.load(Ordering::SeqCst)
        );
    }
}
