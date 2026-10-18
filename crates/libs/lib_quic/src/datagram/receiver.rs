use super::{
    header::{DATAGRAM_HEADER_SIZE, DatagramHeader},
    packet::ReceivedDatagram,
    stats::DatagramStats,
};
use crate::runtime::*;
use lib_utils::time::Duration;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use tracing::{debug, warn};
use webtrans::Session;

#[derive(Clone)]
pub struct DatagramReceiver {
    session: Session,
    stats: Arc<DatagramStats>,
}

impl DatagramReceiver {
    pub fn new(session: Session, stats: Arc<DatagramStats>) -> Self {
        Self { session, stats }
    }

    pub async fn receive(&self) -> Option<ReceivedDatagram> {
        #[cfg(not(target_arch = "wasm32"))]
        let dtg = { self.session.read_datagram().await };

        #[cfg(target_arch = "wasm32")]
        let dtg = self.session.recv_datagram().await;

        match dtg {
            Ok(raw) => {
                if raw.len() < DATAGRAM_HEADER_SIZE {
                    warn!("Received malformed datagram: too short");
                    self.stats.recv_errors.fetch_add(1, Ordering::Relaxed);
                    return None;
                }

                self.stats.packets_received.fetch_add(1, Ordering::Relaxed);
                self.stats
                    .bytes_received
                    .fetch_add(raw.len() as u64, Ordering::Relaxed);

                let header = match DatagramHeader::from_bytes(&raw[0..DATAGRAM_HEADER_SIZE]) {
                    Ok(h) => h,
                    Err(_) => return None,
                };

                Some(ReceivedDatagram {
                    typ: header.typ,
                    identity: header.identity,
                    sequence: header.sequence,
                    flags: header.flags,
                    timestamp: header.timestamp,
                    data: raw.slice(DATAGRAM_HEADER_SIZE..),
                    raw,
                })
            }
            Err(e) => {
                debug!("Failed to receive datagram: {}", e);
                self.stats.recv_errors.fetch_add(1, Ordering::Relaxed);
                None
            }
        }
    }

    #[inline(always)]
    pub async fn receive_timeout(&self, timeout: Duration) -> Option<ReceivedDatagram> {
        tokio::time::timeout(timeout, self.receive()).await.ok()?
    }

    #[inline(always)]
    pub fn stats(&self) -> Arc<DatagramStats> {
        self.stats.clone()
    }
}
