//! CopyRect: вертикальный сдвиг.
//! dy = dst_y - src_y (скролл «контент вверх» даёт dy < 0).

use std::ops::Range;

use crate::consts::{TILE_H, TILE_MASK_WORDS_4K, TILE_W};

pub const STRIP_W: usize = 256;
pub const MAX_ROWS: usize = 2176;
pub const MAX_MOVES: usize = 16; // 4096 / STRIP_W
pub const MOVES_MAX_BYTES: usize = 5 + MAX_MOVES * 10;
const MIN_VOTES: u16 = 24;
const MIN_RUN: usize = 48;
const SLOTS: usize = 8192;
const EMPTY: u16 = u16::MAX;
const DUP: u16 = u16::MAX - 1;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MoveRect {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub dy: i16,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct MoveList {
    items: [MoveRect; MAX_MOVES],
    len: usize,
}

impl MoveList {
    pub fn as_slice(&self) -> &[MoveRect] {
        &self.items[..self.len]
    }

    fn push(&mut self, m: MoveRect) -> bool {
        let Some(slot) = self.items.get_mut(self.len) else {
            return false;
        };
        *slot = m;
        self.len += 1;
        true
    }

    /// Склеивает соседние полосы с тем же dy по общей части их высоты.
    fn push_or_merge(&mut self, m: MoveRect) {
        if let Some(last) = self.items[..self.len].last_mut() {
            let y0 = last.y.max(m.y);
            let y1 = (last.y + last.h).min(m.y + m.h);
            let common = y1.saturating_sub(y0);
            let tallest = last.h.max(m.h);
            if last.dy == m.dy
                && last.x + last.w == m.x
                && u32::from(common) * 4 >= u32::from(tallest) * 3
            {
                (last.y, last.h, last.w) = (y0, common, last.w + m.w);
                return;
            }
        }
        self.push(m);
    }
}

/// Сдвиг на месте. None, если прямоугольник выходит за буфер.
/// BGRA prev: bpp = 4; плоскости Y/Co/Cg: bpp = 1.
pub fn apply_move(buf: &mut [u8], stride: usize, bpp: usize, m: MoveRect) -> Option<()> {
    let (x, y) = (usize::from(m.x), usize::from(m.y));
    let (w, h) = (usize::from(m.w), usize::from(m.h));
    let src_y = y.checked_add_signed(-isize::from(m.dy))?;
    if (x + w) * bpp > stride || (y.max(src_y) + h) * stride > buf.len() {
        return None;
    }
    for i in 0..h {
        // При сдвиге вниз идём снизу вверх, чтобы не затереть источник.
        let r = if m.dy > 0 { h - 1 - i } else { i };
        let src = (src_y + r) * stride + x * bpp;
        buf.copy_within(src..src + w * bpp, (y + r) * stride + x * bpp);
    }
    Some(())
}

/// 4 независимые дорожки: нет длинной цепочки зависимостей по умножению.
fn row_hash(row: &[u8]) -> u64 {
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    const SEED: u64 = 0xcbf2_9ce4_8422_2325;
    let mut lanes = [SEED, SEED ^ 1, SEED ^ 2, SEED ^ 3];
    let mix = |h: u64, c: &[u8; 8]| {
        (h ^ u64::from_le_bytes(*c))
            .wrapping_mul(PRIME)
            .rotate_left(23)
    };
    let (words, _) = row.as_chunks::<8>();
    let (quads, tail) = words.as_chunks::<4>();
    for quad in quads {
        for (lane, word) in lanes.iter_mut().zip(quad) {
            *lane = mix(*lane, word);
        }
    }
    for (lane, word) in lanes.iter_mut().zip(tail) {
        *lane = mix(*lane, word);
    }
    lanes[0] ^ lanes[1].rotate_left(17) ^ lanes[2].rotate_left(31) ^ lanes[3].rotate_left(47)
}

/// Голосов за один dy, после которых дальше можно не хешировать.
/// Выборку "каждая N-я строка" не используем: она резонирует с высотой строки текста.
const ENOUGH_VOTES: u16 = 48;

#[derive(Debug)]
pub struct ScrollDetector {
    table: Box<[(u64, u16)]>,
    votes: Box<[u16]>,
    /// dy прошлого кадра по полосам, 0 = нет подсказки.
    hints: [i16; MAX_MOVES],
}

impl Default for ScrollDetector {
    fn default() -> Self {
        Self {
            table: vec![(0, EMPTY); SLOTS].into_boxed_slice(),
            votes: vec![0; 2 * MAX_ROWS].into_boxed_slice(),
            hints: [0; MAX_MOVES],
        }
    }
}

impl ScrollDetector {
    /// Был ли сдвиг в прошлом вызове: тогда `detect` стоит запускать без предварительного diff.
    pub fn has_hint(&self) -> bool {
        self.hints.iter().any(|&dy| dy != 0)
    }

    pub fn clear_hints(&mut self) {
        self.hints = [0; MAX_MOVES];
    }

    fn slot(&self, hash: u64) -> usize {
        let mut i = (hash >> 32) as usize % SLOTS;
        // Строк не больше MAX_ROWS < SLOTS, свободный слот всегда есть.
        while self.table[i].1 != EMPTY && self.table[i].0 != hash {
            i = (i + 1) % SLOTS;
        }
        i
    }

    /// Ищет сдвиг по всем полосам. prev и curr: BGRA с одним stride (в байтах).
    /// Вызывать только когда грязных тайлов много (например, > 20%).
    pub fn detect(
        &mut self,
        prev: &[u8],
        curr: &[u8],
        stride: usize,
        width: usize,
        height: usize,
    ) -> MoveList {
        let mut moves = MoveList::default();
        let fits = height <= MAX_ROWS
            && width <= MAX_MOVES * STRIP_W
            && width * 4 <= stride
            && prev.len() >= stride * height
            && curr.len() >= stride * height;
        if fits {
            for x in (0..width).step_by(STRIP_W) {
                let w = STRIP_W.min(width - x);
                if let Some(m) = self.detect_strip(prev, curr, stride, x, w, height) {
                    moves.push_or_merge(m);
                }
            }
        }
        moves
    }

    fn detect_strip(
        &mut self,
        prev: &[u8],
        curr: &[u8],
        stride: usize,
        x: usize,
        w: usize,
        rows: usize,
    ) -> Option<MoveRect> {
        let strip = x / STRIP_W;
        let hint = std::mem::take(self.hints.get_mut(strip)?);
        let row = |y: usize| -> Range<usize> { y * stride + x * 4..y * stride + (x + w) * 4 };
        // Достаточно убедиться, что изменений не меньше порога.
        let enough = (0..rows)
            .filter(|&y| prev[row(y)] != curr[row(y)])
            .take(usize::from(MIN_VOTES))
            .count()
            == usize::from(MIN_VOTES);
        if !enough {
            return None;
        }

        // Быстрый путь: скролл обычно продолжается с той же скоростью.
        let mut found = None;
        if hint != 0 {
            found = verify(prev, curr, row, rows, isize::from(hint));
        }
        if found.is_none() {
            let dy = self.vote(prev, curr, row, rows)?;
            found = verify(prev, curr, row, rows, dy);
        }
        let (dy, start, len) = found?;
        self.hints[strip] = dy as i16;
        Some(MoveRect {
            x: x as u16,
            y: start as u16,
            w: w as u16,
            h: len as u16,
            dy: dy as i16,
        })
    }

    fn vote(
        &mut self,
        prev: &[u8],
        curr: &[u8],
        row: impl Fn(usize) -> Range<usize>,
        rows: usize,
    ) -> Option<isize> {
        self.table.fill((0, EMPTY));
        self.votes.fill(0);
        for y in 0..rows {
            let h = row_hash(&prev[row(y)]);
            let i = self.slot(h);
            // Повторяющиеся строки (пустые, разделители) не голосуют.
            let id = if self.table[i].1 == EMPTY {
                y as u16
            } else {
                DUP
            };
            self.table[i] = (h, id);
        }
        for y in 0..rows {
            if prev[row(y)] == curr[row(y)] {
                continue;
            }
            let (_, py) = self.table[self.slot(row_hash(&curr[row(y)]))];
            if py == EMPTY || py == DUP {
                continue;
            }
            let i = y + MAX_ROWS - usize::from(py);
            self.votes[i] += 1;
            if i != MAX_ROWS && self.votes[i] >= ENOUGH_VOTES {
                return Some(i as isize - MAX_ROWS as isize);
            }
        }
        let (best, &n) = self.votes.iter().enumerate().max_by_key(|(_, n)| **n)?;
        let dy = best as isize - MAX_ROWS as isize;
        (n >= MIN_VOTES && dy != 0).then_some(dy)
    }
}

/// Самый длинный участок точного совпадения при сдвиге dy: (dy, начало, длина).
/// Отклоняется, если реально изменившихся строк в нём мало (пустой фон).
fn verify(
    prev: &[u8],
    curr: &[u8],
    row: impl Fn(usize) -> Range<usize>,
    rows: usize,
    dy: isize,
) -> Option<(isize, usize, usize)> {
    let need = usize::from(MIN_VOTES);
    let (mut start, mut len) = (0, 0);
    let (mut run, mut run_gain) = (0, 0);
    for y in 0..rows {
        let same = y
            .checked_add_signed(-dy)
            .filter(|&s| s < rows)
            .is_some_and(|s| curr[row(y)] == prev[row(s)]);
        if !same {
            (run, run_gain) = (0, 0);
            continue;
        }
        run += 1;
        if run_gain < need {
            run_gain += usize::from(curr[row(y)] != prev[row(y)]);
        }
        if run_gain >= need && run > len {
            (start, len) = (y + 1 - run, run);
        }
    }
    (len >= MIN_RUN).then_some((dy, start, len))
}

/// Помечает тайлы, которых касается прямоугольник назначения.
pub fn mark_tiles(m: MoveRect, tiles_x: usize, bits: &mut [u64; TILE_MASK_WORDS_4K]) {
    let (x, y) = (usize::from(m.x), usize::from(m.y));
    let (w, h) = (usize::from(m.w), usize::from(m.h));
    if w == 0 || h == 0 {
        return;
    }
    for ty in y / TILE_H..=(y + h - 1) / TILE_H {
        for tx in x / TILE_W..=(x + w - 1) / TILE_W {
            let i = ty * tiles_x + tx;
            if let Some(word) = bits.get_mut(i / 64) {
                *word |= 1 << (i % 64);
            }
        }
    }
}

/// Переносит счётчики повторов и их дедлайны вместе со сдвигом, не сбрасывая таймер.
/// Уже уточнённые тайлы (`repeats == 0`) остаются 0; «мыльные» едут со своим старым `due_ms`.
pub fn propagate_repeats(m: MoveRect, tiles_x: usize, repeats: &mut [u8], due_ms: &mut [u32]) {
    let (x, y, w, h) = (
        usize::from(m.x),
        usize::from(m.y),
        usize::from(m.w),
        usize::from(m.h),
    );
    if w == 0 || h == 0 || m.dy == 0 {
        return;
    }

    let ty_start = y / TILE_H;
    let ty_end = (y + h - 1) / TILE_H;
    let tx_start = x / TILE_W;
    let tx_end = (x + w - 1) / TILE_W;
    let ty_count = ty_end - ty_start + 1;

    for step in 0..ty_count {
        // При сдвиге вниз (dy > 0) идём снизу вверх, чтобы не затереть ещё не прочитанный источник.
        let ty = if m.dy > 0 {
            ty_end - step
        } else {
            ty_start + step
        };
        let top = (ty * TILE_H).max(y);
        let bottom = ((ty + 1) * TILE_H).min(y + h) - 1;
        let (Some(s0), Some(s1)) = (
            top.checked_add_signed(-isize::from(m.dy)),
            bottom.checked_add_signed(-isize::from(m.dy)),
        ) else {
            continue;
        };
        let full_y = top == ty * TILE_H && bottom + 1 == (ty + 1) * TILE_H;

        for tx in tx_start..=tx_end {
            let dst = ty * tiles_x + tx;
            let Some(&cur_r) = repeats.get(dst) else {
                continue;
            };
            let full_x = tx * TILE_W >= x && (tx + 1) * TILE_W <= x + w;
            let (mut best_r, mut best_d) = if full_y && full_x {
                (0u8, u32::MAX)
            } else {
                (cur_r, if cur_r > 0 { due_ms[dst] } else { u32::MAX })
            };

            for sy in s0 / TILE_H..=s1 / TILE_H {
                let src = sy * tiles_x + tx;
                if let (Some(&r), Some(&d)) = (repeats.get(src), due_ms.get(src))
                    && r > 0
                {
                    best_r = best_r.max(r);
                    best_d = best_d.min(d);
                }
            }

            repeats[dst] = best_r;
            if best_r > 0 {
                due_ms[dst] = best_d;
            }
        }
    }
}

/// Если исходный тайл ещё не доставлен, тайл назначения тоже надо дослать.
pub fn propagate_pending(m: MoveRect, tiles_x: usize, pending: &mut [u64; TILE_MASK_WORDS_4K]) {
    let before = *pending; // 2 КБ на стеке: источник и назначение пересекаются
    let bit = |mask: &[u64; TILE_MASK_WORDS_4K], i: usize| {
        mask.get(i / 64).is_some_and(|w| w >> (i % 64) & 1 == 1)
    };
    let (x, y, w, h) = (
        usize::from(m.x),
        usize::from(m.y),
        usize::from(m.w),
        usize::from(m.h),
    );
    if w == 0 || h == 0 {
        return;
    }
    for ty in y / TILE_H..=(y + h - 1) / TILE_H {
        // Строки источника для части этого тайла, попавшей в прямоугольник.
        let top = (ty * TILE_H).max(y);
        let bottom = ((ty + 1) * TILE_H).min(y + h) - 1;
        let (Some(s0), Some(s1)) = (
            top.checked_add_signed(-isize::from(m.dy)),
            bottom.checked_add_signed(-isize::from(m.dy)),
        ) else {
            continue;
        };
        for tx in x / TILE_W..=(x + w - 1) / TILE_W {
            let stale = (s0 / TILE_H..=s1 / TILE_H).any(|sy| bit(&before, sy * tiles_x + tx));
            let i = ty * tiles_x + tx;
            if stale && let Some(word) = pending.get_mut(i / 64) {
                *word |= 1 << (i % 64);
            }
        }
    }
}

/// [seq u16][frame_id u16][count u8] + count * [x y w h dy], всё LE.
/// Повторять в начале каждой датаграммы кадра.
pub fn encode_moves(
    seq: u16,
    frame_id: u16,
    moves: &MoveList,
    out: &mut [u8; MOVES_MAX_BYTES],
) -> usize {
    out[0..2].copy_from_slice(&seq.to_le_bytes());
    out[2..4].copy_from_slice(&frame_id.to_le_bytes());
    out[4] = moves.len as u8;
    let mut at = 5;
    for m in moves.as_slice() {
        for v in [m.x, m.y, m.w, m.h, m.dy as u16] {
            out[at..at + 2].copy_from_slice(&v.to_le_bytes());
            at += 2;
        }
    }
    at
}

/// Возвращает (seq, frame_id, moves, прочитано байт). Вход недоверенный.
pub fn decode_moves(buf: &[u8]) -> Option<(u16, u16, MoveList, usize)> {
    let (head, rest) = buf.split_first_chunk::<5>()?;
    let count = usize::from(head[4]);
    if count > MAX_MOVES {
        return None;
    }
    let body = rest.get(..count * 10)?;
    let mut moves = MoveList::default();
    for rec in body.as_chunks::<10>().0 {
        let v = |i: usize| u16::from_le_bytes([rec[i], rec[i + 1]]);
        moves.push(MoveRect {
            x: v(0),
            y: v(2),
            w: v(4),
            h: v(6),
            dy: v(8) as i16,
        });
    }
    let seq = u16::from_le_bytes([head[0], head[1]]);
    let frame_id = u16::from_le_bytes([head[2], head[3]]);
    Some((seq, frame_id, moves, 5 + count * 10))
}

#[derive(Debug, PartialEq, Eq)]
pub enum CopyAction {
    Apply,
    Ignore,
    /// Пропущен хотя бы один сдвиг: запросить полное обновление.
    Resync,
}

#[derive(Debug)]
pub struct CopySequence {
    last: u16,
}

impl CopySequence {
    /// После ключевого кадра обе стороны начинают с last = 0, первый seq = 1.
    pub fn new() -> Self {
        Self { last: 0 }
    }

    pub fn accept(&mut self, seq: u16) -> CopyAction {
        match seq.wrapping_sub(self.last) {
            1 => {
                self.last = seq;
                CopyAction::Apply
            }
            0 | 0x8000.. => CopyAction::Ignore,
            // Разрыв: принимаем новый seq, иначе приём встанет навсегда.
            _ => {
                self.last = seq;
                CopyAction::Resync
            }
        }
    }
}

impl Default for CopySequence {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 640;
    const H: usize = 480;
    const S: usize = W * 4;

    fn noise(seed: u32) -> Vec<u8> {
        let mut v = seed | 1;
        (0..S * H)
            .map(|_| {
                v ^= v << 13;
                v ^= v >> 17;
                v ^= v << 5;
                v as u8
            })
            .collect()
    }

    fn scrolled(prev: &[u8], dy: i16) -> Vec<u8> {
        let mut curr = noise(99); // открывшаяся область заполнена новым
        for y in 0..H {
            if let Some(src) = y.checked_add_signed(-isize::from(dy)).filter(|&s| s < H) {
                curr[y * S..(y + 1) * S].copy_from_slice(&prev[src * S..(src + 1) * S]);
            }
        }
        curr
    }

    fn check(dy: i16) {
        let prev = noise(7);
        let curr = scrolled(&prev, dy);
        let moves = ScrollDetector::default().detect(&prev, &curr, S, W, H);
        assert_eq!(moves.as_slice().len(), 1);
        let m = moves.as_slice()[0];
        assert_eq!((m.x, m.w, m.dy), (0, W as u16, dy));
        assert_eq!(usize::from(m.h), H - usize::from(dy.unsigned_abs()));

        let mut shifted = prev.clone();
        assert!(apply_move(&mut shifted, S, 4, m).is_some());
        let rows = usize::from(m.y)..usize::from(m.y + m.h);
        assert!(shifted[rows.start * S..rows.end * S] == curr[rows.start * S..rows.end * S]);
    }

    #[test]
    fn detects_and_applies_both_directions() {
        check(-37);
        check(53);
    }

    #[test]
    fn scrollbar_strip_does_not_break_others() {
        let prev = noise(7);
        let mut curr = scrolled(&prev, -40);
        let other = noise(1234);
        for y in 0..H {
            let r = y * S + 512 * 4..(y + 1) * S;
            curr[r.clone()].copy_from_slice(&other[r]);
        }
        let moves = ScrollDetector::default().detect(&prev, &curr, S, W, H);
        assert_eq!(
            moves.as_slice(),
            &[MoveRect {
                x: 0,
                y: 0,
                w: 512,
                h: 440,
                dy: -40
            }]
        );
    }

    #[test]
    fn static_frame_has_no_moves() {
        let prev = noise(7);
        let moves = ScrollDetector::default().detect(&prev, &prev, S, W, H);
        assert!(moves.as_slice().is_empty());
    }

    #[test]
    fn wire_roundtrip_and_truncation() {
        let mut moves = MoveList::default();
        moves.push(MoveRect {
            x: 1,
            y: 2,
            w: 3,
            h: 4,
            dy: -5,
        });
        let mut out = [0; MOVES_MAX_BYTES];
        let n = encode_moves(1, 9, &moves, &mut out);
        let Some((seq, frame, got, used)) = decode_moves(&out[..n]) else {
            panic!("decode")
        };
        assert_eq!((seq, frame, used), (1, 9, n));
        assert_eq!(got.as_slice(), moves.as_slice());
        assert!(decode_moves(&out[..n - 1]).is_none());
    }

    #[test]
    fn rejects_out_of_bounds() {
        let mut buf = vec![0; 64 * 64];
        let m = MoveRect {
            x: 0,
            y: 0,
            w: 64,
            h: 64,
            dy: 1,
        };
        assert!(apply_move(&mut buf, 64, 1, m).is_none());
    }

    #[test]
    fn sequence_handles_duplicates_gaps_and_wrap() {
        let mut s = CopySequence::new();
        assert_eq!(s.accept(1), CopyAction::Apply);
        assert_eq!(s.accept(1), CopyAction::Ignore);
        assert_eq!(s.accept(3), CopyAction::Resync);
        s.last = u16::MAX;
        assert_eq!(s.accept(0), CopyAction::Apply);
        assert_eq!(s.accept(u16::MAX), CopyAction::Ignore);
    }

    #[test]
    fn pending_source_marks_destination() {
        let mut p = [0u64; TILE_MASK_WORDS_4K];
        p[0] = 1 << 20; // тайл (0, 1) при tiles_x = 20
        propagate_pending(
            MoveRect {
                x: 0,
                y: 0,
                w: 32,
                h: 32,
                dy: -16,
            },
            20,
            &mut p,
        );
        assert_eq!(p[0], 1 | 1 << 20);
    }
}
