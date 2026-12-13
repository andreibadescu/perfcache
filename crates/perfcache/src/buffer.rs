//! A lossy buffer of read records, so reads do not take the policy lock.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use perfcache_core::policy::NodeId;

/// Most records per buffer. A full buffer drops records until it is drained.
pub(crate) const READ_BUFFER_SIZE: usize = 256;

/// Fixed slots filled by concurrent readers and emptied by the lock holder.
///
/// Records can be lost when the buffer is full or races a drain. A lost record only
/// costs one access in the eviction policy's statistics.
#[derive(Debug)]
pub(crate) struct ReadBuffer {
    slots: Box<[AtomicU64]>,
    tail: AtomicUsize,
}

impl ReadBuffer {
    pub(crate) fn new(slots: usize) -> Self {
        Self {
            slots: (0..slots.max(1)).map(|_| AtomicU64::new(0)).collect(),
            tail: AtomicUsize::new(0),
        }
    }

    /// Bytes allocated for the records.
    pub(crate) fn allocation_size(&self) -> usize {
        self.slots.len() * size_of::<AtomicU64>()
    }

    /// Adds a record and returns whether the buffer is now full and should be drained.
    pub(crate) fn push(&self, node: NodeId, hash: u64) -> bool {
        let index = self.tail.fetch_add(1, Ordering::Relaxed);
        if let Some(slot) = self.slots.get(index) {
            slot.store(encode(node, hash), Ordering::Release);
        }
        index + 1 >= self.slots.len()
    }

    /// Takes every record written so far. Call it with the policy lock held.
    pub(crate) fn drain(&self, mut apply: impl FnMut(NodeId, u32)) {
        let filled = self.tail.swap(0, Ordering::AcqRel).min(self.slots.len());
        for slot in &self.slots[..filled] {
            let record = slot.swap(0, Ordering::Acquire);
            if record != 0 {
                let (node, check) = decode(record);
                apply(node, check);
            }
        }
    }
}

/// Packs the node id plus one (so a record is never zero) with the low 32 bits of
/// the key hash, which the drain uses to skip ids reused by another key.
fn encode(node: NodeId, hash: u64) -> u64 {
    ((u64::from(node) + 1) << 32) | (hash & 0xFFFF_FFFF)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "both halves fit in 32 bits by construction"
)]
fn decode(record: u64) -> (NodeId, u32) {
    (((record >> 32) - 1) as NodeId, record as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drained(buffer: &ReadBuffer) -> Vec<(NodeId, u32)> {
        let mut out = Vec::new();
        buffer.drain(|node, check| out.push((node, check)));
        out
    }

    #[test]
    fn round_trips_records_in_order() {
        let buffer = ReadBuffer::new(READ_BUFFER_SIZE);
        assert!(!buffer.push(0, 0xAAAA_BBBB_CCCC_DDDD));
        assert!(!buffer.push(NodeId::MAX - 1, 7));
        assert_eq!(
            drained(&buffer),
            vec![(0, 0xCCCC_DDDD), (NodeId::MAX - 1, 7)]
        );
        assert_eq!(drained(&buffer), [] as [(u32, u32); 0]);
    }

    #[test]
    fn reports_full_and_drops_overflow() {
        let buffer = ReadBuffer::new(READ_BUFFER_SIZE);
        let full: Vec<bool> = (0..NodeId::try_from(READ_BUFFER_SIZE).unwrap() + 10)
            .map(|n| buffer.push(n, 1))
            .collect();
        assert!(!full[READ_BUFFER_SIZE - 2]);
        assert!(full[READ_BUFFER_SIZE - 1]);
        assert!(full[READ_BUFFER_SIZE + 5]);
        let records = drained(&buffer);
        assert_eq!(records.len(), READ_BUFFER_SIZE);
        assert_eq!(
            records.last(),
            Some(&(NodeId::try_from(READ_BUFFER_SIZE).unwrap() - 1, 1))
        );
        assert!(!buffer.push(5, 1));
    }
}
