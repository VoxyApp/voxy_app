use crate::datagram::ReceivedDatagram;
use std::collections::BTreeMap;

pub struct JitterBuffer {
    packets: BTreeMap<u32, ReceivedDatagram>,
    next_expected: Option<u32>,
    max_size: usize,
    next: Vec<ReceivedDatagram>,
}

impl JitterBuffer {
    pub fn new(max_size: usize) -> Self {
        Self {
            packets: BTreeMap::new(),
            next_expected: None,
            max_size,
            next: Vec::with_capacity(8),
        }
    }

    pub fn push(&mut self, datagram: ReceivedDatagram) -> &[ReceivedDatagram] {
        let seq = datagram.sequence;

        if self.next_expected.is_none() {
            self.next_expected = Some(seq);
        }

        let expected = self.next_expected.unwrap();

        let diff = seq.wrapping_sub(expected);

        // Если diff > u32::MAX / 2, значит seq "старее" expected
        if diff > u32::MAX / 2 {
            return &[];
        }

        self.packets.insert(seq, datagram);
        self.next.clear();

        // Выдаем все последовательные пакеты
        while let Some(packet) = self.packets.remove(&self.next_expected.unwrap()) {
            self.next.push(packet);
            self.next_expected = Some(self.next_expected.unwrap().wrapping_add(1));
        }

        // Ограничиваем размер буфера
        while self.packets.len() > self.max_size {
            if let Some((&oldest_seq, _)) = self.packets.iter().next() {
                self.packets.remove(&oldest_seq);
            }
        }

        &self.next
    }

    pub fn clear(&mut self) {
        self.packets.clear();
        self.next_expected = None;
    }

    pub fn len(&self) -> usize {
        self.packets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.packets.is_empty()
    }

    #[cfg(test)]
    pub fn next_expected(&self) -> Option<u32> {
        self.next_expected
    }

    #[cfg(test)]
    pub fn contains_key(&self, seq: u32) -> bool {
        self.packets.contains_key(&seq)
    }

    #[cfg(test)]
    pub fn packets(&self) -> &BTreeMap<u32, ReceivedDatagram> {
        &self.packets
    }
}

#[cfg(test)]
mod tests {
    use bytes::{Bytes, BytesMut};

    use crate::{
        datagram::{DatagramType, ReceivedDatagram, Slot},
        Ssrc,
    };

    use super::*;

    fn test_datagram(seq: u32) -> ReceivedDatagram {
        let mut bytes = BytesMut::new();

        bytes.extend_from_slice(&[DatagramType::Voice.as_byte()]);
        bytes.extend_from_slice(&3_u32.to_le_bytes());
        bytes.extend_from_slice(&seq.to_le_bytes());
        bytes.extend_from_slice(&[0_u8]);
        bytes.extend_from_slice(&0_u16.to_le_bytes());
        bytes.extend_from_slice(format!("packet{}", seq).as_bytes());

        let raw = bytes.freeze();

        ReceivedDatagram {
            typ: DatagramType::Voice,
            sequence: seq,
            ssrc: Ssrc(3),
            slot: Slot::new(1),
            flags: 0,
            timestamp: 0,
            data: Bytes::from(format!("packet{}", seq)),
            raw,
        }
    }

    #[test]
    fn test_jitter_buffer_new() {
        let jitter = JitterBuffer::new(10);
        assert_eq!(jitter.len(), 0);
        assert_eq!(jitter.next_expected(), None);
    }

    #[test]
    fn test_jitter_buffer_push_in_order() {
        let mut jitter = JitterBuffer::new(10);

        let ready = jitter.push(test_datagram(1));
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].sequence, 1);
        assert_eq!(jitter.next_expected(), Some(2));
        assert_eq!(jitter.len(), 0);

        let ready = jitter.push(test_datagram(2));
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].sequence, 2);
        assert_eq!(jitter.next_expected(), Some(3));
        assert_eq!(jitter.len(), 0);
    }

    #[test]
    fn test_jitter_buffer_push_out_of_order() {
        let mut jitter = JitterBuffer::new(10);

        // Первый пакет 3 → next_expected = 3
        let ready = jitter.push(test_datagram(3));
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].sequence, 3);
        assert_eq!(jitter.next_expected(), Some(4));
        assert_eq!(jitter.len(), 0);

        // Пакет 1 — старый, игнорируется
        let ready = jitter.push(test_datagram(1));
        assert_eq!(ready.len(), 0);
        assert_eq!(jitter.next_expected(), Some(4));
        assert_eq!(jitter.len(), 0);

        // Пакет 4 — следующий
        let ready = jitter.push(test_datagram(4));
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].sequence, 4);
        assert_eq!(jitter.next_expected(), Some(5));
        assert_eq!(jitter.len(), 0);
    }

    #[test]
    fn test_jitter_buffer_with_gaps() {
        let mut jitter = JitterBuffer::new(10);

        // Пакет 1 — первый, готов
        let ready = jitter.push(test_datagram(1));
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].sequence, 1);
        assert_eq!(jitter.next_expected(), Some(2));
        assert_eq!(jitter.len(), 0);

        // Пакет 3 — ждет 2
        let ready = jitter.push(test_datagram(3));
        assert_eq!(ready.len(), 0);
        assert_eq!(jitter.next_expected(), Some(2));
        assert_eq!(jitter.len(), 1);
        assert!(jitter.contains_key(3));

        // Пакет 5 — ждет 2
        let ready = jitter.push(test_datagram(5));
        assert_eq!(ready.len(), 0);
        assert_eq!(jitter.next_expected(), Some(2));
        assert_eq!(jitter.len(), 2);
        assert!(jitter.contains_key(3));
        assert!(jitter.contains_key(5));

        // Пакет 2 — отпускает 2, 3
        let ready = jitter.push(test_datagram(2));
        assert_eq!(ready.len(), 2);
        assert_eq!(ready[0].sequence, 2);
        assert_eq!(ready[1].sequence, 3);
        assert_eq!(jitter.next_expected(), Some(4));
        assert_eq!(jitter.len(), 1);
        assert!(jitter.contains_key(5));

        // Пакет 4 — отпускает 4, 5
        let ready = jitter.push(test_datagram(4));
        assert_eq!(ready.len(), 2);
        assert_eq!(ready[0].sequence, 4);
        assert_eq!(ready[1].sequence, 5);
        assert_eq!(jitter.next_expected(), Some(6));
        assert_eq!(jitter.len(), 0);
    }

    #[test]
    fn test_jitter_buffer_duplicate_packets() {
        let mut jitter = JitterBuffer::new(10);

        jitter.push(test_datagram(1));
        jitter.push(test_datagram(2));

        assert_eq!(jitter.next_expected(), Some(3));
        assert_eq!(jitter.len(), 0);

        let ready = jitter.push(test_datagram(1));
        assert_eq!(ready.len(), 0);
        assert_eq!(jitter.next_expected(), Some(3));
        assert_eq!(jitter.len(), 0);
    }

    #[test]
    fn test_jitter_buffer_max_size_oldest_dropped() {
        let mut jitter = JitterBuffer::new(3);

        // Пакет 2 — первый, сразу готов
        let ready = jitter.push(test_datagram(2));
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].sequence, 2);
        assert_eq!(jitter.next_expected(), Some(3));
        assert_eq!(jitter.len(), 0);

        // Пакет 3 — следующий, готов
        let ready = jitter.push(test_datagram(3));
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].sequence, 3);
        assert_eq!(jitter.next_expected(), Some(4));
        assert_eq!(jitter.len(), 0);

        // Пакет 4 — следующий, готов
        let ready = jitter.push(test_datagram(4));
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].sequence, 4);
        assert_eq!(jitter.next_expected(), Some(5));
        assert_eq!(jitter.len(), 0);

        // Пакет 6 — ждет 5
        let ready = jitter.push(test_datagram(6));
        assert_eq!(ready.len(), 0);
        assert_eq!(jitter.next_expected(), Some(5));
        assert_eq!(jitter.len(), 1);
        assert!(jitter.contains_key(6));

        // Пакет 7 — ждет 5
        let ready = jitter.push(test_datagram(7));
        assert_eq!(ready.len(), 0);
        assert_eq!(jitter.next_expected(), Some(5));
        assert_eq!(jitter.len(), 2);
        assert!(jitter.contains_key(6));
        assert!(jitter.contains_key(7));

        // Пакет 8 — ждет 5, буфер полон (3)
        let ready = jitter.push(test_datagram(8));
        assert_eq!(ready.len(), 0);
        assert_eq!(jitter.next_expected(), Some(5));
        assert_eq!(jitter.len(), 3);
        assert!(jitter.contains_key(6));
        assert!(jitter.contains_key(7));
        assert!(jitter.contains_key(8));

        // Пакет 9 — вытесняет 6
        let ready = jitter.push(test_datagram(9));
        assert_eq!(ready.len(), 0);
        assert_eq!(jitter.next_expected(), Some(5));
        assert_eq!(jitter.len(), 3);
        assert!(!jitter.contains_key(6));
        assert!(jitter.contains_key(7));
        assert!(jitter.contains_key(8));
        assert!(jitter.contains_key(9));
    }

    #[test]
    fn test_jitter_buffer_max_size_with_expected() {
        let mut jitter = JitterBuffer::new(3);

        // Пакет 2 — первый, готов
        let ready = jitter.push(test_datagram(2));
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].sequence, 2);
        assert_eq!(jitter.next_expected(), Some(3));
        assert_eq!(jitter.len(), 0);

        // Пакет 4 — ждет 3
        let ready = jitter.push(test_datagram(4));
        assert_eq!(ready.len(), 0);
        assert_eq!(jitter.next_expected(), Some(3));
        assert_eq!(jitter.len(), 1);
        assert!(jitter.contains_key(4));

        // Пакет 5 — ждет 3
        let ready = jitter.push(test_datagram(5));
        assert_eq!(ready.len(), 0);
        assert_eq!(jitter.next_expected(), Some(3));
        assert_eq!(jitter.len(), 2);
        assert!(jitter.contains_key(5));

        // Пакет 6 — ждет 3
        let ready = jitter.push(test_datagram(6));
        assert_eq!(ready.len(), 0);
        assert_eq!(jitter.next_expected(), Some(3));
        assert_eq!(jitter.len(), 3);
        assert!(jitter.contains_key(6));

        // Пакет 7 — вытесняет 4 (самый старый)
        let ready = jitter.push(test_datagram(7));
        assert_eq!(ready.len(), 0);
        assert_eq!(jitter.next_expected(), Some(3));
        assert_eq!(jitter.len(), 3);
        assert!(!jitter.contains_key(4)); // 4 вытеснен
        assert!(jitter.contains_key(5));
        assert!(jitter.contains_key(6));
        assert!(jitter.contains_key(7));

        // Пакет 3 — отпускает только 3, 4 потерян
        let ready = jitter.push(test_datagram(3));
        assert_eq!(ready.len(), 1); // только 3
        assert_eq!(ready[0].sequence, 3);
        assert_eq!(jitter.next_expected(), Some(4)); // ждем 4
        assert_eq!(jitter.len(), 3); // 5, 6, 7 остаются
    }

    #[test]
    fn test_jitter_buffer_clear() {
        let mut jitter = JitterBuffer::new(10);

        // Пакет 2 — первый, готов
        let ready = jitter.push(test_datagram(2));
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].sequence, 2);
        assert_eq!(jitter.next_expected(), Some(3));

        // Пакет 4 — ждет 3
        let ready = jitter.push(test_datagram(4));
        assert_eq!(ready.len(), 0);
        assert_eq!(jitter.len(), 1);
        assert!(jitter.contains_key(4));

        jitter.clear();
        assert_eq!(jitter.len(), 0);
        assert_eq!(jitter.next_expected(), None);
    }

    #[test]
    fn test_jitter_buffer_old_packets_ignored() {
        let mut jitter = JitterBuffer::new(10);

        jitter.push(test_datagram(3));
        jitter.push(test_datagram(1));
        jitter.push(test_datagram(2));

        assert_eq!(jitter.next_expected(), Some(4));

        let ready = jitter.push(test_datagram(1));
        assert_eq!(ready.len(), 0);
        assert_eq!(jitter.next_expected(), Some(4));
    }

    #[test]
    fn test_jitter_buffer_wraparound() {
        let mut jitter = JitterBuffer::new(10);

        // Начинаем с почти максимального значения
        let start = u32::MAX - 2;

        // Пакет u32::MAX - 2 — первый, готов
        let ready = jitter.push(test_datagram(start));
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].sequence, start);
        assert_eq!(jitter.next_expected(), Some(u32::MAX - 1));

        // Пакет u32::MAX - 1 — готов
        let ready = jitter.push(test_datagram(u32::MAX - 1));
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].sequence, u32::MAX - 1);
        assert_eq!(jitter.next_expected(), Some(u32::MAX));

        // Пакет u32::MAX — готов
        let ready = jitter.push(test_datagram(u32::MAX));
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].sequence, u32::MAX);
        assert_eq!(jitter.next_expected(), Some(0)); // wrapping_add

        // Пакет 0 — готов (после переполнения)
        let ready = jitter.push(test_datagram(0));
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].sequence, 0);
        assert_eq!(jitter.next_expected(), Some(1));

        // Пакет 1 — готов
        let ready = jitter.push(test_datagram(1));
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].sequence, 1);
        assert_eq!(jitter.next_expected(), Some(2));
    }
}
