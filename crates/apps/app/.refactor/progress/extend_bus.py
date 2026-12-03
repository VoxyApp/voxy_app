"""Apply the approved minimal bus overflow policy outside the opened app root.
Run from app. Source files were inspected before this patch; no git writes.
"""

from pathlib import Path

root = Path("../../libs/lib_bus/src")
p = root / "kind.rs"
s = p.read_text(encoding="utf-8")
s = s.replace(
    "pub trait BusKind",
    """/// Delivery policy for a subscriber whose bounded queue is full.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverflowPolicy {
    /// Existing lossless behavior: a slow subscriber applies backpressure.
    #[default]
    Block,
    /// Discard this event for a full subscriber; only suitable for lossy streams.
    DropNewest,
    /// Close a lagging subscription; reload a snapshot after disconnection.
    Disconnect,
}

pub trait BusKind""",
    1,
)
s = s.replace(
    "    const CHANNEL_CAPACITY: usize;",
    """    const CHANNEL_CAPACITY: usize;

    /// Defaults to existing blocking delivery. Snapshot consumers may select
    /// Disconnect to isolate slow subscribers without silent event loss.
    const OVERFLOW_POLICY: OverflowPolicy = OverflowPolicy::Block;""",
    1,
)
p.write_text(s, encoding="utf-8")
p = root / "lib.rs"
s = p.read_text(encoding="utf-8").replace(
    "pub use kind::BusKind;", "pub use kind::{BusKind, OverflowPolicy};"
)
p.write_text(s, encoding="utf-8")
p = root / "publisher.rs"
s = p.read_text(encoding="utf-8").replace(
    "use crate::kind::BusKind;", "use crate::kind::{BusKind, OverflowPolicy};"
)
old = """                // trace!(subscribers = self.subscribers.len(), "broadcast");
                for sub in self.subscribers.values() {
                    let _ = sub.send(payload.clone());
                }"""
new = """                self.subscribers.retain(|_, sub| match K::OVERFLOW_POLICY {
                    OverflowPolicy::Block => sub.send(payload.clone()).is_ok(),
                    policy => match sub.try_send(payload.clone()) {
                        Ok(()) => true,
                        Err(crossfire::TrySendError::Disconnected(_)) => false,
                        Err(crossfire::TrySendError::Full(_)) => {
                            policy == OverflowPolicy::DropNewest
                        }
                    },
                });"""
if old not in s:
    raise SystemExit("Publisher fanout differs; refusing to overwrite")
s = s.replace(old, new, 1)
p.write_text(s, encoding="utf-8")
