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

/// Bytes accounted per entry on top of its key and value.
///
/// Like the L1 cache, it assumes the table and policy have just doubled, plus the
/// value's reference-count header and a share of the frequency sketch.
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
            .map(|i| {
                let capacity = limit / count + u64::from(i < limit % count);
                Mutex::new(Shard {
                    table: HashTable::new(),
                    policy: Policy::new(capacity),
                })
            })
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
        let stored = match shard.table.find_entry(hash, |e| *e.key == *key) {
            Ok(mut occupied) => {
                if shard
                    .policy
                    .update(occupied.get().node, weight, &mut evicted)
                {
                    let entry = occupied.get_mut();
                    entry.value = Arc::from(value);
                    entry.version = version;
                    entry.expires_at = expires_at;
                    true
                } else {
                    occupied.remove();
                    false
                }
            }
            Err(absent) => match shard.policy.insert(hash, weight, &mut evicted) {
                Some(node) => {
                    let entry = Entry {
                        key: key.into(),
                        value: Arc::from(value),
                        hash,
                        node,
                        version,
                        expires_at,
                    };
                    absent.into_table().insert_unique(hash, entry, |e| e.hash);
                    true
                }
                None => false,
            },
        };
        for Evicted { id, hash } in &evicted {
            if let Ok(occupied) = shard.table.find_entry(*hash, |e| e.node == *id) {
                occupied.remove();
            }
        }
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

    /// Returns the accounted bytes of all entries. It never exceeds the limit.
    pub fn accounted(&self) -> u64 {
        (0..self.shards.len())
            .map(|i| self.lock(i).policy.weight())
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

    /// Returns the accounted weight of an entry.
    pub fn weight(&self, key: &[u8], value: &[u8]) -> u64 {
        (key.len() + value.len()) as u64 + entry_overhead()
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

    #[test]
    fn accounted_size_stays_under_the_limit() {
        let store = Store::new(64 * 1024, 4);
        let value = vec![0u8; 500];
        for i in 0..2_000u32 {
            store.set(&i.to_le_bytes(), &value, 0);
            assert!(store.accounted() <= 64 * 1024);
        }
        assert!(store.evictions() > 0);
        assert_eq!(
            store.len() as u64 * store.weight(&0u32.to_le_bytes(), &value),
            store.accounted()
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
