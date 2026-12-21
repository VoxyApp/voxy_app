//! Симулятор сети для `StreamRx`: потери, джиттер, переупорядочивание, дубликаты, дрейф часов,
//! перезапуск отправителя, обрывы. Время виртуальное и детерминированное.

use lib_media::engine::{PushOutcome, RxConfig, RxEvent, StreamRx};
use lib_utils::test::target_test;

const FRAME_US: u64 = 20_000;

#[derive(Clone, Copy, Debug)]
struct Pkt {
    seq: u32,
    ts: u32,
    arrival_us: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ev {
    Packet(u32),
    Conceal,
    Silence,
}

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn unit(&mut self) -> f64 {
        (self.next() % 1_000_000) as f64 / 1_000_000.0
    }
}

/// Поток из `n` пакетов с периодом `period_us` и базовой сетевой задержкой.
fn stream(n: u32, start_seq: u32, start_ts: u32, period_us: f64, base_us: u64) -> Vec<Pkt> {
    (0..n)
        .map(|i| Pkt {
            seq: start_seq.wrapping_add(i),
            ts: start_ts.wrapping_add(i.wrapping_mul(960)),
            arrival_us: (i as f64 * period_us) as u64 + base_us,
        })
        .collect()
}

struct Outcome {
    events: Vec<Ev>,
    rx: StreamRx<u32>,
    max_buffered: usize,
    /// Тик (1-based), на котором сыгран пакет с данным номером.
    play_tick: Vec<(u32, usize)>,
}

fn simulate(cfg: RxConfig, mut pkts: Vec<Pkt>, ticks: usize) -> Outcome {
    pkts.sort_by_key(|p| p.arrival_us);
    let mut rx = StreamRx::<u32>::new(cfg);
    let (mut i, mut events, mut play_tick, mut max_buffered) = (0, Vec::new(), Vec::new(), 0);
    for k in 1..=ticks {
        let now = k as u64 * FRAME_US;
        while i < pkts.len() && pkts[i].arrival_us <= now {
            let p = pkts[i];
            rx.push(p.seq, p.ts, p.arrival_us, p.seq);
            i += 1;
        }
        let ev = match rx.pop() {
            RxEvent::Packet(s) => {
                play_tick.push((s, k));
                Ev::Packet(s)
            }
            RxEvent::Conceal => Ev::Conceal,
            RxEvent::Silence => Ev::Silence,
        };
        events.push(ev);
        max_buffered = max_buffered.max(rx.buffered_frames());
    }
    Outcome {
        events,
        rx,
        max_buffered,
        play_tick,
    }
}

fn played(o: &Outcome) -> Vec<u32> {
    o.events
        .iter()
        .filter_map(|e| {
            if let Ev::Packet(s) = e {
                Some(*s)
            } else {
                None
            }
        })
        .collect()
}

fn longest_non_packet_run_after_start(o: &Outcome) -> usize {
    let first = o
        .events
        .iter()
        .position(|e| matches!(e, Ev::Packet(_)))
        .unwrap_or(0);
    let (mut best, mut cur) = (0, 0);
    for e in &o.events[first..] {
        if matches!(e, Ev::Packet(_)) {
            cur = 0;
        } else {
            cur += 1;
            best = best.max(cur);
        }
    }
    best
}

#[target_test]
fn clean_stream_is_played_in_order_with_stable_delay() {
    let o = simulate(
        RxConfig::default(),
        stream(200, 0, 0, 20_000.0, 10_000),
        215,
    );
    assert_eq!(played(&o), (0..200).collect::<Vec<_>>());
    let s = o.rx.stats();
    assert_eq!((s.lost, s.late, s.duplicate, s.resyncs), (0, 0, 0, 0));
    assert!(
        o.max_buffered <= 4,
        "задержка не должна расти: {}",
        o.max_buffered
    );
}

#[target_test]
fn single_loss_is_concealed_once_and_the_stream_continues() {
    let mut p = stream(120, 0, 0, 20_000.0, 10_000);
    p.retain(|x| x.seq != 50);
    let o = simulate(RxConfig::default(), p, 135);
    let want: Vec<u32> = (0..120).filter(|s| *s != 50).collect();
    assert_eq!(played(&o), want);
    let pos49 = o.events.iter().position(|e| *e == Ev::Packet(49)).unwrap();
    assert_eq!(o.events[pos49 + 1], Ev::Conceal);
    assert_eq!(o.events[pos49 + 2], Ev::Packet(51));
    assert_eq!(o.rx.stats().lost, 1);
}

#[target_test]
fn burst_loss_recovers_without_accumulating_delay() {
    let mut p = stream(200, 0, 0, 20_000.0, 10_000);
    p.retain(|x| !(40..60).contains(&x.seq));
    let o = simulate(RxConfig::default(), p, 215);
    let tick = |s: u32| {
        o.play_tick
            .iter()
            .find(|(q, _)| *q == s)
            .map(|(_, t)| *t as i64)
    };
    let before = tick(39).unwrap() - 39;
    let after = tick(60).unwrap() - 60;
    assert!(
        after - before <= 5,
        "после обрыва задержка выросла на {} кадров",
        after - before
    );
    assert_eq!(*played(&o).last().unwrap(), 199);
}

#[target_test]
fn reordering_within_the_window_loses_nothing() {
    let mut p = stream(200, 0, 0, 20_000.0, 10_000);
    for pair in p.chunks_exact_mut(2) {
        let (a, b) = (pair[0].arrival_us, pair[1].arrival_us);
        pair[0].arrival_us = b;
        pair[1].arrival_us = a;
    }
    let o = simulate(RxConfig::default(), p, 215);
    assert_eq!(played(&o), (0..200).collect::<Vec<_>>());
    assert_eq!(o.rx.stats().lost, 0);
}

#[target_test]
fn duplicates_are_dropped_and_counted() {
    let mut p = stream(100, 0, 0, 20_000.0, 10_000);
    let dups: Vec<Pkt> = p
        .iter()
        .map(|x| Pkt {
            arrival_us: x.arrival_us + 3_000,
            ..*x
        })
        .collect();
    p.extend(dups);
    let o = simulate(RxConfig::default(), p, 115);
    assert_eq!(played(&o), (0..100).collect::<Vec<_>>());
    assert!(o.rx.stats().duplicate + o.rx.stats().late >= 99);
}

#[target_test]
fn sequence_and_timestamp_wraparound_are_transparent() {
    let o = simulate(
        RxConfig::default(),
        stream(200, u32::MAX - 50, u32::MAX - 50 * 960, 20_000.0, 10_000),
        215,
    );
    let want: Vec<u32> = (0..200u32)
        .map(|i| (u32::MAX - 50).wrapping_add(i))
        .collect();
    assert_eq!(played(&o), want);
    assert_eq!(o.rx.stats().lost, 0);
}

#[target_test]
fn sender_restart_resyncs_and_playback_resumes() {
    let mut p = stream(100, 5000, 5000 * 960, 20_000.0, 10_000);
    // Через 2 с отправитель перезапускается: нумерация и таймстамп с нуля.
    let restart_at = 100 * 20_000 + 30_000;
    let mut fresh = stream(100, 0, 0, 20_000.0, 10_000);
    for x in &mut fresh {
        x.arrival_us += restart_at;
    }
    p.extend(fresh);
    let o = simulate(RxConfig::default(), p, 215);
    assert_eq!(o.rx.stats().resyncs, 1);
    let tail = played(&o);
    assert!(
        tail.ends_with(&[96, 97, 98, 99]) || tail.contains(&99),
        "{:?}",
        &tail[tail.len().saturating_sub(8)..]
    );
    assert!(longest_non_packet_run_after_start(&o) <= 30);
}

#[target_test]
fn total_outage_conceals_briefly_then_rebuffers_and_recovers() {
    let mut p = stream(300, 0, 0, 20_000.0, 10_000);
    p.retain(|x| !(100..150).contains(&x.seq)); // 1 с тишины в канале
    let o = simulate(RxConfig::default(), p, 320);
    let s = o.rx.stats();
    assert!(s.rebuffers >= 1, "{s:?}");
    assert_eq!(*played(&o).last().unwrap(), 299);
    // Маскировка не длится дольше лимита подряд.
    let (mut run, mut worst) = (0, 0);
    for e in &o.events {
        if *e == Ev::Conceal {
            run += 1;
            worst = worst.max(run);
        } else {
            run = 0;
        }
    }
    assert!(
        worst
            <= RxConfig::default().max_conceal_run as usize
                + RxConfig::default().gap_conceal_frames as usize
                + 1,
        "{worst}"
    );
}

#[target_test]
fn random_jitter_never_stalls_and_keeps_invariants() {
    for (jit_ms, min_played_pct) in [(5u64, 99.0), (15, 97.0), (40, 90.0), (80, 80.0)] {
        for seed in 0..20u64 {
            let mut rng = Lcg(seed * 7919 + jit_ms);
            let mut p = stream(1500, 0, 0, 20_000.0, 10_000);
            for x in &mut p {
                x.arrival_us += (rng.unit() * (jit_ms * 1000) as f64) as u64;
            }
            let o = simulate(RxConfig::default(), p, 1520);
            let seqs = played(&o);
            assert!(
                seqs.windows(2).all(|w| w[1] > w[0]),
                "jit={jit_ms} seed={seed}: порядок нарушен"
            );
            assert_eq!(o.events.len(), 1520);
            let pct = seqs.len() as f64 / 1500.0 * 100.0;
            assert!(
                pct >= min_played_pct,
                "jit={jit_ms} seed={seed}: сыграно {pct:.1}%"
            );
            assert!(
                longest_non_packet_run_after_start(&o) <= 40,
                "jit={jit_ms} seed={seed}: поток встал"
            );
            assert!(
                o.max_buffered <= 12,
                "jit={jit_ms} seed={seed}: буфер {}",
                o.max_buffered
            );
        }
    }
}

#[target_test]
fn fast_sender_clock_does_not_grow_latency() {
    // Отправитель быстрее на 0.1% (1000 ppm), 10 минут виртуального времени.
    let n = 30_000u32;
    let o = simulate(
        RxConfig::default(),
        stream(n, 0, 0, 19_980.0, 10_000),
        30_020,
    );
    let s = o.rx.stats();
    assert_eq!(s.resyncs, 0, "{s:?}");
    assert!(
        o.max_buffered <= (o.rx.target_delay_frames() as usize) + 3,
        "{}",
        o.max_buffered
    );
    assert!(
        (10..=90).contains(&s.discarded_overflow),
        "ожидалось ≈30 сброшенных: {s:?}"
    );
}

#[target_test]
fn slow_sender_clock_costs_only_occasional_concealment() {
    let n = 30_000u32;
    let o = simulate(
        RxConfig::default(),
        stream(n, 0, 0, 20_020.0, 10_000),
        29_950,
    );
    let s = o.rx.stats();
    assert_eq!(s.resyncs, 0, "{s:?}");
    assert!(s.underflow + s.lost < 200, "{s:?}");
    assert!(o.max_buffered <= 6);
    assert!(longest_non_packet_run_after_start(&o) <= 12);
}

#[target_test]
fn target_delay_grows_with_jitter_and_shrinks_back_slowly() {
    let mut rng = Lcg(42);
    let mut p = stream(6000, 0, 0, 20_000.0, 10_000);
    // Первые 1000 пакетов — спокойно; 1000..2000 — джиттер 60 мс; дальше — снова спокойно.
    for x in &mut p {
        if (1000..2000).contains(&x.seq) {
            x.arrival_us += (rng.unit() * 60_000.0) as u64;
        }
    }
    let cfg = RxConfig::default();
    let calm = simulate(cfg, p[..1000].to_vec(), 1010);
    let target_calm = calm.rx.target_delay_frames();
    let busy = simulate(cfg, p[..2000].to_vec(), 2010);
    let target_busy = busy.rx.target_delay_frames();
    let after = simulate(cfg, p.clone(), 6010);
    let target_after = after.rx.target_delay_frames();
    eprintln!("target calm={target_calm} busy={target_busy} after={target_after}");
    assert!(
        target_busy > target_calm,
        "задержка должна вырасти при джиттере"
    );
    assert!(
        target_after < target_busy,
        "и вернуться при спокойном канале"
    );
}

#[target_test]
fn fuzzed_input_keeps_internal_invariants() {
    for seed in 0..200u64 {
        let mut rng = Lcg(seed + 1);
        let cfg = RxConfig::default();
        let mut rx = StreamRx::<u32>::new(cfg);
        let mut now = 0u64;
        let mut last_played: Option<u32> = None;
        let mut resyncs_seen = 0;
        for step in 0..3000u32 {
            now += rng.next() % 30_000;
            for _ in 0..(rng.next() % 3) {
                let base = (step / 2) as i64;
                let seq = match rng.next() % 10 {
                    0 => rng.next() as u32,               // мусорный номер
                    1 => (base + 5000) as u32,            // далеко вперёд
                    2 => base.saturating_sub(100) as u32, // сильно позади
                    _ => (base + (rng.next() % 8) as i64 - 3).max(0) as u32,
                };
                let before = rx.stats().resyncs;
                let out = rx.push(seq, seq.wrapping_mul(960), now, seq);
                if out == PushOutcome::Resynced || rx.stats().resyncs != before {
                    resyncs_seen += 1;
                    last_played = None; // нумерация потока сменилась
                }
            }
            if let RxEvent::Packet(s) = rx.pop() {
                if let Some(prev) = last_played {
                    assert!(
                        (s.wrapping_sub(prev) as i32) > 0,
                        "seed={seed}: порядок нарушен {prev} -> {s}"
                    );
                }
                last_played = Some(s);
            }
            assert!(rx.buffered_frames() <= 64, "seed={seed}: буфер за ёмкостью");
        }
        let _ = resyncs_seen;
    }
}

#[target_test]
fn stale_packets_after_rebuffer_are_never_replayed() {
    // Регресс: во время повторной буферизации запоздавший дубликат уже проигранного пакета
    // сдвигал `next_seq` назад, и фрагмент речи звучал дважды.
    let mut rx = StreamRx::<u32>::new(RxConfig::default());
    let mut now = 0u64;
    let mut seen = Vec::new();
    for s in 0..12u32 {
        now += FRAME_US;
        rx.push(s, s * 960, now, s);
        if let RxEvent::Packet(p) = rx.pop() {
            seen.push(p);
        }
    }
    // Обрыв: пакетов нет, пока буфер не уйдёт в повторную буферизацию.
    for _ in 0..40 {
        now += FRAME_US;
        if let RxEvent::Packet(p) = rx.pop() {
            seen.push(p);
        }
    }
    assert!(rx.stats().rebuffers >= 1);
    // Приходит запоздавший дубликат уже проигранного пакета.
    assert_eq!(rx.push(7, 7 * 960, now, 7), PushOutcome::Late);
    for s in 30..40u32 {
        now += FRAME_US;
        rx.push(s, s * 960, now, s);
        if let RxEvent::Packet(p) = rx.pop() {
            seen.push(p);
        }
    }
    assert!(
        seen.windows(2).all(|w| w[1] > w[0]),
        "повторное воспроизведение: {seen:?}"
    );
}
