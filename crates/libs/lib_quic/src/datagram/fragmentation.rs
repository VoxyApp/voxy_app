use crate::datagram::{DatagramFlags, ReceivedDatagram};
use bytes::{Bytes, BytesMut};
use std::collections::BTreeMap;

pub struct FragmentAssembler {
    fragments: BTreeMap<u32, Vec<Bytes>>, // ключ — timestamp
}

impl FragmentAssembler {
    pub fn new() -> Self {
        Self {
            fragments: BTreeMap::new(),
        }
    }

    /// Добавляет фрагмент по ключу `key`.
    /// Возвращает собранное сообщение, когда приходит `is_last = true`.
    pub fn push_fragment(&mut self, key: u32, fragment: Bytes, is_last: bool) -> Option<Bytes> {
        let fragments = self.fragments.entry(key).or_default();
        fragments.push(fragment);

        if is_last {
            let fragments = self.fragments.remove(&key).unwrap();
            let total_size: usize = fragments.iter().map(|b| b.len()).sum();
            let mut full = BytesMut::with_capacity(total_size);
            for frag in fragments {
                full.extend_from_slice(&frag);
            }
            Some(full.freeze())
        } else {
            None
        }
    }

    /// Удобная обёртка над `push_fragment`, берёт ключ из `datagram.timestamp`.
    pub fn push(&mut self, datagram: ReceivedDatagram) -> Option<Bytes> {
        let is_last = datagram.flags.contains(DatagramFlags::LAST_FRAGMENT);
        self.push_fragment(datagram.timestamp, datagram.data, is_last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::QuicClient;
    use crate::server::QuicServer;
    use crate::tls::TlsLoader;
    use bytes::Bytes;
    use std::net::SocketAddr;
    use std::path::Path;
    use std::sync::Once;
    use std::time::Duration;
    use tokio::time;
    use tracing::info;

    #[tokio::test]
    async fn test_fragment_assembler() {
        let mut assembler = FragmentAssembler::new();

        let data1 = Bytes::from("part1");
        let data2 = Bytes::from("part2");
        let data3 = Bytes::from("part3");

        let result1 = assembler.push_fragment(1, data1, false);
        assert!(result1.is_none());

        let result2 = assembler.push_fragment(1, data2, false);
        assert!(result2.is_none());

        let result3 = assembler.push_fragment(1, data3, true);
        assert!(result3.is_some());

        let assembled = result3.unwrap();
        assert_eq!(assembled, Bytes::from("part1part2part3"));
    }
}
