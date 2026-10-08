use std::collections::BTreeMap;

use bytes::{Bytes, BytesMut};

pub struct FragmentAssembler {
    fragments: BTreeMap<u32, Vec<Bytes>>,
}

impl FragmentAssembler {
    pub fn new() -> Self {
        Self {
            fragments: BTreeMap::new(),
        }
    }

    pub fn push_fragment(&mut self, seq: u32, fragment: Bytes, is_last: bool) -> Option<Bytes> {
        let fragments = self.fragments.entry(seq).or_insert_with(Vec::new);
        fragments.push(fragment);

        if is_last {
            let mut full = BytesMut::new();
            let fragments = self.fragments.remove(&seq).unwrap();

            // Предварительно рассчитываем размер
            let total_size: usize = fragments.iter().map(|b| b.len()).sum();
            full.reserve(total_size);

            for frag in fragments {
                full.extend_from_slice(&frag);
            }
            Some(full.freeze())
        } else {
            None
        }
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
