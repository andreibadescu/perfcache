//! The server's entries: lock-sharded tables with W-TinyLFU eviction under a
//! memory limit, versions from one global counter and TTLs.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use hashbrown::HashTable;
use perfcache_core::policy::{Evicted, NodeId};
use perfcache_core::slot::{key_hash, slot_of_hash};
use perfcache_core::{FrequencySketch, Policy};

/// Milliseconds on the store's clock. 0 in `expires_at` means never.
type Millis = u64;

#[derive(Debug)]
struct Entry {
    key: Box<[u8]>,
    value: Arc<[u8]>,
    hash: u64,
    node: NodeId,
    version: u64,
    expires_at: Millis,
}

impl Entry {
    fn is_expired(&self, now: Millis) -> bool {
        self.expires_at != 0 && self.expires_at <= now
    }
}

#[derive(Debug)]
struct Shard {
    table: HashTable<Entry>,
    policy: Policy,
    /// This shard's share of the memory limit, for its entries and its structures.
    budget: u64,
    /// How many entries the table holds before it must grow, without removed ones.
    slots: usize,
}

impl Shard {
    fn new(budget: u64) -> Self {
        let mut shard = Self {
            table: HashTable::new(),
            policy: Policy::new(budget),
            budget,
            slots: 0,
        };
        shard.fit(&mut Vec::new());
        shard
    }

    /// Bytes the table and policy allocate, whatever they hold.
    fn structure(&self) -> u64 {
        (self.table.allocation_size() + self.policy.allocation_size()) as u64
    }

    /// Removes evicted entries from the table.
    fn drop_evicted(&mut self, evicted: &[Evicted]) {
        for Evicted { id, hash } in evicted {
            if let Ok(occupied) = self.table.find_entry(*hash, |e| e.node == *id) {
                occupied.remove();
            }
        }
    }

    /// The policy's capacity: what the structures leave of the budget, but no more
    /// than the entries could ever use once the structures have grown for them, so
    /// a filling shard sizes its window and protected segments for its steady state.
    fn entry_capacity(&self) -> u64 {
        // A full table has 8/7 slots per entry, each with a control byte.
        let least = ((size_of::<Entry>() + 1) * 8 / 7
            + Policy::NODE_BYTES
            + size_of::<NodeId>()
            + FrequencySketch::BYTES_PER_ENTRY) as u64;
        let left = self.budget.saturating_sub(self.structure());
        let Some(average) = self.policy.weight().checked_div(self.policy.len() as u64) else {
            return left;
        };
        let most = u128::from(self.budget) * u128::from(average) / u128::from(average + least);
        left.min(u64::try_from(most).unwrap_or(u64::MAX))
    }

    /// Sets the policy's capacity for the current structures and entries, evicting
    /// until the entries fit. Call it after anything that can grow the table or the policy.
    fn fit(&mut self, evicted: &mut Vec<Evicted>) {
        let start = evicted.len();
        let capacity = self.entry_capacity();
        self.policy.set_capacity(capacity, evicted);
        self.drop_evicted(&evicted[start..]);
    }

    /// Makes sure the table can take one more entry, growing only when the live
    /// entries need it and the budget can pay for it.
    ///
    /// hashbrown doubles a table whose free slots are used up unless at most half
    /// of it is live, and removed entries use up free slots. While the live entries
    /// plus an eighth still fit, the table is rebuilt at its size instead, which
    /// clears them. A larger table, and the policy reserved to match it, must fit in
    /// the budget with the entries; if not, the policy's next victims are evicted
    /// until the live entries fit the current size. The structures therefore only
    /// grow when affordable and never outgrow the budget.
    fn reserve_one(&mut self, evicted: &mut Vec<Evicted>) -> bool {
        if self.table.len() < self.table.capacity() {
            return true;
        }
        let needed = |live: usize| live + live / 8 + 1;
        if needed(self.table.len()) > self.slots && self.grow_affordable() {
            let fresh = HashTable::<Entry>::with_capacity(needed(self.table.len()));
            let slots = fresh.capacity();
            self.rebuild(fresh);
            self.policy.reserve(slots + 1);
            self.slots = slots;
            return true;
        }
        if self.slots == 0 {
            // Not even a first table fits the budget.
            return false;
        }
        while !self.table.is_empty() && needed(self.table.len()) > self.slots {
            let start = evicted.len();
            self.policy.evict_one(evicted);
            self.drop_evicted(&evicted[start..]);
        }
        self.rebuild(HashTable::with_capacity(self.slots));
        true
    }

    /// Whether the budget can pay for the table to grow, checked before allocating.
    ///
    /// The live entries plus an eighth need at most 9/7 of the current slots, so
    /// the buckets double and the new table allocates at most twice the current
    /// one, or one small first table. The policy is reserved for the doubled slots.
    fn grow_affordable(&self) -> bool {
        let current = self.table.allocation_size() as u64;
        // A first table has at most 8 buckets, each with a control byte, plus a group.
        let first = (8 * (size_of::<Entry>() + 1) + 16) as u64;
        let table = if current == 0 { first } else { 2 * current };
        let grown_slots = (2 * self.slots).max(self.slots + 8);
        let after = table + self.policy.allocation_for(grown_slots + 1) as u64;
        self.policy.weight() + after <= self.budget
    }

    fn rebuild(&mut self, mut fresh: HashTable<Entry>) {
        for entry in self.table.drain() {
            fresh.insert_unique(entry.hash, entry, |e| e.hash);
        }
        self.table = fresh;
    }
}

/// A value read from the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The value.
    pub value: Arc<[u8]>,
    /// The version written with it.
    pub version: u64,
    /// Remaining time to live in milliseconds, 0 for none.
    pub ttl_ms: u64,
}

/// What a write did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Written {
    /// The write's version.
    pub version: u64,
    /// Whether the entry was kept. A refused entry is removed, never left stale.
    pub stored: bool,
}

/// The value's reference-count header, allocated with every entry.
const ARC_HEADER: u64 = 2 * size_of::<usize>() as u64;

/// The most an entry can cost beyond its key and value, with the table and policy
/// just doubled. The store accounts what they really allocate; this bound only
/// checks that a shard can hold the largest entry.
#[must_use]
pub fn entry_overhead() -> u64 {
    let table = ((size_of::<Entry>() + 1) * 16).div_ceil(7);
    let policy = 2 * (Policy::NODE_BYTES + size_of::<NodeId>() + FrequencySketch::BYTES_PER_ENTRY);
    let arc_header = 2 * size_of::<usize>();
    (table + policy + arc_header) as u64
}

/// All stored entries.
#[derive(Debug)]
pub struct Store {
    shards: Box<[Mutex<Shard>]>,
    mask: usize,
    version: AtomicU64,
    evictions: AtomicU64,
    rejections: AtomicU64,
    origin: Instant,
    limit: u64,
}

impl Store {
    /// Creates a store that accounts at most `limit` bytes over `shards` shards, a
    /// power of two of at most 16,384.
    #[must_use]
    pub fn new(limit: u64, shards: usize) -> Self {
        let count = shards as u64;
        let shards = (0..count)
            .map(|i| Mutex::new(Shard::new(limit / count + u64::from(i < limit % count))))
            .collect();
        Self {
            shards,
            mask: shards_mask(count),
            version: AtomicU64::new(0),
            evictions: AtomicU64::new(0),
            rejections: AtomicU64::new(0),
            origin: Instant::now(),
            limit,
        }
    }

    /// Returns the key's value, or `None` if absent or expired.
    pub fn get(&self, key: &[u8]) -> Option<Found> {
        let (hash, mut shard) = self.shard(key);
        let now = self.now();
        let Some(entry) = shard.table.find(hash, |e| *e.key == *key) else {
            // Misses count too, so a key read often is admitted when it is written.
            shard.policy.record_miss(hash);
            return None;
        };
        if entry.is_expired(now) {
            let node = entry.node;
            remove(&mut shard, hash, node);
            return None;
        }
        let found = Found {
            value: entry.value.clone(),
            version: entry.version,
            ttl_ms: if entry.expires_at == 0 {
                0
            } else {
                entry.expires_at - now
            },
        };
        let node = entry.node;
        shard.policy.access(node);
        Some(found)
    }

    /// Writes a value with a TTL in milliseconds (0 for none) and returns its version.
    pub fn set(&self, key: &[u8], value: &[u8], ttl_ms: u64) -> Written {
        let (hash, mut shard) = self.shard(key);
        let now = self.now();
        let expires_at = if ttl_ms == 0 {
            0
        } else {
            now.saturating_add(ttl_ms).max(1)
        };
        let weight = self.weight(key, value);
        // Versions are taken under the shard lock, so they follow the write order per key.
        let version = self.version.fetch_add(1, Ordering::Relaxed) + 1;
        let shard = &mut *shard;
        let mut evicted = Vec::new();
        let kept = if let Ok(mut occupied) = shard.table.find_entry(hash, |e| *e.key == *key) {
            let node = occupied.get().node;
            if shard.policy.update(node, weight, &mut evicted) {
                let entry = occupied.get_mut();
                entry.value = Arc::from(value);
                entry.version = version;
                entry.expires_at = expires_at;
                Some(node)
            } else {
                occupied.remove();
                None
            }
        } else {
            shard
                .policy
                .insert(hash, weight, &mut evicted)
                .and_then(|node| {
                    shard.drop_evicted(&evicted);
                    let before = evicted.len();
                    if !shard.reserve_one(&mut evicted) {
                        shard.policy.remove(node);
                        return None;
                    }
                    if evicted[before..].iter().any(|e| e.id == node) {
                        return None;
                    }
                    let entry = Entry {
                        key: key.into(),
                        value: Arc::from(value),
                        hash,
                        node,
                        version,
                        expires_at,
                    };
                    shard.table.insert_unique(hash, entry, |e| e.hash);
                    Some(node)
                })
        };
        shard.drop_evicted(&evicted);
        // The write may have grown the policy or the table, which leaves less of the
        // budget for entries, possibly not enough for this one.
        let before = evicted.len();
        shard.fit(&mut evicted);
        let stored = kept.is_some_and(|node| evicted[before..].iter().all(|e| e.id != node));
        self.evictions
            .fetch_add(evicted.len() as u64, Ordering::Relaxed);
        if !stored {
            self.rejections.fetch_add(1, Ordering::Relaxed);
        }
        Written { version, stored }
    }

    /// Deletes a key. Returns the delete's version if the key existed.
    pub fn delete(&self, key: &[u8]) -> Option<u64> {
        let (hash, mut shard) = self.shard(key);
        let node = shard.table.find(hash, |e| *e.key == *key)?.node;
        let version = self.version.fetch_add(1, Ordering::Relaxed) + 1;
        remove(&mut shard, hash, node);
        Some(version)
    }

    /// Removes expired entries from one shard. Call it for each index in turn.
    pub fn sweep(&self, index: usize) -> usize {
        let mut shard = self.lock(index % self.shards.len());
        let now = self.now();
        let shard = &mut *shard;
        let mut removed = 0;
        shard.table.retain(|entry| {
            let expired = entry.is_expired(now);
            if expired {
                shard.policy.remove(entry.node);
                removed += 1;
            }
            !expired
        });
        removed
    }

    /// Returns the accounted bytes: every entry's key, value and header plus what the
    /// tables and policies allocate. It stays within the limit outside a rebuild.
    pub fn accounted(&self) -> u64 {
        (0..self.shards.len())
            .map(|i| {
                let shard = self.lock(i);
                shard.policy.weight() + shard.structure()
            })
            .sum()
    }

    /// Returns the number of entries.
    pub fn len(&self) -> usize {
        (0..self.shards.len())
            .map(|i| self.lock(i).table.len())
            .sum()
    }

    /// Returns whether the store is empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Returns the configured limit in bytes.
    pub fn limit(&self) -> u64 {
        self.limit
    }

    /// Returns how many entries were evicted to stay under the limit.
    pub fn evictions(&self) -> u64 {
        self.evictions.load(Ordering::Relaxed)
    }

    /// Returns how many writes the eviction policy refused.
    pub fn rejections(&self) -> u64 {
        self.rejections.load(Ordering::Relaxed)
    }

    /// Returns the number of shards.
    pub fn shard_count(&self) -> usize {
        self.shards.len()
    }

    /// Returns an entry's weight: its key, its value and the value's header. Its
    /// table slot and policy node count in the structures' allocations instead.
    pub fn weight(&self, key: &[u8], value: &[u8]) -> u64 {
        (key.len() + value.len()) as u64 + ARC_HEADER
    }

    fn shard(&self, key: &[u8]) -> (u64, MutexGuard<'_, Shard>) {
        let hash = key_hash(key);
        let index = usize::from(slot_of_hash(hash)) & self.mask;
        (hash, self.lock(index))
    }

    fn lock(&self, index: usize) -> MutexGuard<'_, Shard> {
        self.shards[index]
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn now(&self) -> Millis {
        // Start at 1 so that 0 can mean no expiry.
        u64::try_from(self.origin.elapsed().as_millis()).unwrap_or(u64::MAX - 1) + 1
    }
}

fn shards_mask(count: u64) -> usize {
    usize::try_from(count).unwrap_or(1).saturating_sub(1)
}

fn remove(shard: &mut Shard, hash: u64, node: NodeId) {
    if let Ok(occupied) = shard.table.find_entry(hash, |e| e.node == node) {
        occupied.remove();
        shard.policy.remove(node);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_increase_and_values_round_trip() {
        let store = Store::new(1 << 20, 4);
        let first = store.set(b"k", b"v1", 0);
        let second = store.set(b"k", b"v2", 0);
        assert!(first.stored && second.stored);
        assert!(second.version > first.version);
        let found = store.get(b"k").unwrap();
        assert_eq!(
            (&*found.value, found.version, found.ttl_ms),
            (&b"v2"[..], second.version, 0)
        );
        let deleted = store.delete(b"k").unwrap();
        assert!(deleted > second.version);
        assert_eq!(store.get(b"k"), None);
        assert_eq!(store.delete(b"k"), None);
    }

    #[test]
    fn ttl_counts_down_and_expired_entries_are_swept() {
        let store = Store::new(1 << 20, 1);
        store.set(b"k", b"v", 60_000);
        let ttl = store.get(b"k").unwrap().ttl_ms;
        assert!(ttl <= 60_000 && ttl > 59_000, "ttl {ttl}");
        store.set(b"gone", b"v", 1);
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert_eq!(store.sweep(0), 1);
        assert_eq!(store.len(), 1);
    }

    /// What the store really allocates for its entries and structures. Keys and
    /// values count by length plus the value's header, as `accounted` should.
    fn allocated(store: &Store) -> u64 {
        (0..store.shard_count())
            .map(|i| {
                let shard = store.lock(i);
                let entries: u64 = shard
                    .table
                    .iter()
                    .map(|e| (e.key.len() + e.value.len()) as u64 + ARC_HEADER)
                    .sum();
                entries + (shard.table.allocation_size() + shard.policy.allocation_size()) as u64
            })
            .sum()
    }

    fn table_bytes(store: &Store) -> usize {
        (0..store.shard_count())
            .map(|i| store.lock(i).table.allocation_size())
            .sum()
    }

    #[test]
    fn accounted_size_stays_under_the_limit() {
        for (limit, shards) in [(4u64 << 20, 4), (64 << 20, 16)] {
            let store = Store::new(limit, shards);
            let writes = u32::try_from(limit / 550 * 25).unwrap();
            for i in 0..writes {
                let value = vec![0u8; 100 + (i as usize * 7919) % 900];
                store.set(&i.to_le_bytes(), &value, 0);
                if i % 1_000 == 0 || i + 1 == writes {
                    let real = allocated(&store);
                    assert!(
                        real <= limit,
                        "limit {limit}, write {i}: {real} bytes allocated"
                    );
                    assert_eq!(store.accounted(), real, "limit {limit}, write {i}");
                }
            }
            assert!(store.evictions() > 0);
        }
    }

    #[test]
    fn table_stops_growing_at_steady_state() {
        let limit = 8 << 20;
        let store = Store::new(limit, 8);
        let value = vec![0u8; 500];
        let per_limit = u32::try_from(limit / 500).unwrap();
        let mut after_two = 0;
        for i in 0..per_limit * 20 {
            store.set(&i.to_le_bytes(), &value, 0);
            if i + 1 == per_limit * 2 {
                after_two = table_bytes(&store);
            }
        }
        assert_eq!(
            table_bytes(&store),
            after_two,
            "tables after 20 times the limit"
        );
    }

    #[test]
    fn keys_read_before_they_are_written_win_admission() {
        let store = Store::new(16 * 1024, 1);
        let value = vec![0u8; 500];
        for i in 0..100u32 {
            store.set(&i.to_le_bytes(), &value, 0);
        }
        assert!(
            !store.set(b"new", &value, 0).stored,
            "a rare new key is refused when full"
        );
        for _ in 0..5 {
            assert_eq!(store.get(b"wanted"), None);
        }
        assert!(
            store.set(b"wanted", &value, 0).stored,
            "a key missed often is admitted"
        );
    }

    #[test]
    fn a_refused_rewrite_removes_the_old_value() {
        let store = Store::new(4 * 1024, 1);
        store.set(b"k", b"small", 0);
        let written = store.set(b"k", &vec![0; 8 * 1024], 0);
        assert!(!written.stored);
        assert_eq!(store.get(b"k"), None);
    }
}
