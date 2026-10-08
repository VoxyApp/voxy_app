use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use rustc_hash::FxHashMap;
use std::collections::HashMap;
use std::hint::black_box;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Slot(pub u16);

#[derive(Debug, Clone)]
pub struct SlotState {
    pub seq: u32,
    pub rtp_timestamp: u32,
    pub clock_rate: u32,
    pub packet_interval_ms: u32,
    pub enabled: bool,
}

impl SlotState {
    pub fn new(clock_rate: u32, packet_interval_ms: u32) -> Self {
        Self {
            seq: 1000,
            rtp_timestamp: 48000,
            clock_rate,
            packet_interval_ms,
            enabled: true,
        }
    }

    #[inline(always)]
    pub fn next_sequence(&mut self) -> u32 {
        let seq = self.seq;
        self.seq = self.seq.wrapping_add(1);
        seq
    }

    #[inline(always)]
    pub fn next_timestamp(&mut self) -> u32 {
        let samples = (self.clock_rate * self.packet_interval_ms) / 1000;
        let ts = self.rtp_timestamp;
        self.rtp_timestamp = self.rtp_timestamp.wrapping_add(samples);
        ts
    }
}

// Эмуляция работы со слотами: поиск -> проверка -> инкремент
#[inline(always)]
fn process_incoming_packet<M>(slots: &mut M, slot: Slot) -> Option<(u32, u32)>
where
    M: SlotMap,
{
    let state = slots.get_mut(slot.0)?;
    if !state.enabled {
        return None;
    }
    Some((state.next_sequence(), state.next_timestamp()))
}

// Трейт для унификации тестов
trait SlotMap {
    fn get_mut(&mut self, slot: u16) -> Option<&mut SlotState>;
}

impl SlotMap for HashMap<u16, SlotState> {
    #[inline(always)]
    fn get_mut(&mut self, slot: u16) -> Option<&mut SlotState> {
        self.get_mut(&slot)
    }
}

impl SlotMap for FxHashMap<u16, SlotState> {
    #[inline(always)]
    fn get_mut(&mut self, slot: u16) -> Option<&mut SlotState> {
        self.get_mut(&slot)
    }
}

fn bench_slot_lookup(c: &mut Criterion) {
    let mut group = c.benchmark_group("Slot_Lookup_Pipeline");

    // Тестируем на реалистичном количестве активных слотов в сессии
    for slot_count in [4, 16, 64].iter() {
        let incoming_slots: Vec<Slot> = (0..*slot_count).map(Slot).collect();

        // 1. Инициализация std::collections::HashMap
        let mut std_map: HashMap<u16, SlotState> = HashMap::new();
        for &s in &incoming_slots {
            std_map.insert(s.0, SlotState::new(48_000, 20));
        }

        // 2. Инициализация FxHashMap
        let mut fx_map: FxHashMap<u16, SlotState> = FxHashMap::default();
        for &s in &incoming_slots {
            fx_map.insert(s.0, SlotState::new(48_000, 20));
        }

        // Замер для std::collections::HashMap
        group.bench_with_input(
            BenchmarkId::new("std_HashMap", slot_count),
            slot_count,
            |b, _| {
                let mut idx = 0;
                b.iter(|| {
                    let target_slot = incoming_slots[idx % incoming_slots.len()];
                    idx = idx.wrapping_add(1);

                    let res = process_incoming_packet(&mut std_map, black_box(target_slot));
                    black_box(res);
                });
            },
        );

        // Замер для FxHashMap
        group.bench_with_input(
            BenchmarkId::new("FxHashMap", slot_count),
            slot_count,
            |b, _| {
                let mut idx = 0;
                b.iter(|| {
                    let target_slot = incoming_slots[idx % incoming_slots.len()];
                    idx = idx.wrapping_add(1);

                    let res = process_incoming_packet(&mut fx_map, black_box(target_slot));
                    black_box(res);
                });
            },
        );
    }

    group.finish();
}

criterion_group!(benches, bench_slot_lookup);
criterion_main!(benches);
