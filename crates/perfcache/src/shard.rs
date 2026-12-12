//! One lock-protected part of the cache: a hash table, its eviction policy and a
//! read buffer.

use std::borrow::Borrow;
use std::sync::{
    Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard, TryLockError,
};

use hashbrown::HashTable;
use perfcache_core::policy::{Evicted, NodeId};
use perfcache_core::{FrequencySketch, Policy};

use crate::buffer::ReadBuffer;
use crate::load::Loads;

/// Time in nanoseconds on the cache's clock. `NEVER` is later than any reading.
pub(crate) type Nanos = u64;
pub(crate) const NEVER: Nanos = Nanos::MAX;

#[derive(Debug)]
pub(crate) struct Entry<K, V> {
    pub(crate) key: K,
    pub(crate) value: V,
    hash: u64,
    node: NodeId,
    expires_at: Nanos,
    refresh_at: Nanos,
}

impl<K, V> Entry<K, V> {
    pub(crate) fn is_expired(&self, now: Nanos) -> bool {
        self.expires_at <= now
    }
}

/// What a lookup found.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Lookup<V> {
    /// Present and before its refresh time.
    Fresh(V),
    /// Present, past its refresh time and before its expiry.
    Stale(V),
    /// Present but expired. The caller should remove it.
    Expired,
    /// Not present.
    Missing,
}

/// Bytes added to every entry's weight for the table slot and policy node.
///
/// It assumes the worst case, just after the table and the policy's node list
/// have doubled, so the configured capacity bounds the memory actually allocated.
pub(crate) fn entry_overhead<K, V>() -> u64 {
    // The table grows when 7/8 full, leaving 16/7 slots per entry, plus a control byte each.
    let table = ((size_of::<Entry<K, V>>() + 1) * 16).div_ceil(7);
    let policy = 2 * (Policy::NODE_BYTES + size_of::<NodeId>() + FrequencySketch::BYTES_PER_ENTRY);
    (table + policy) as u64
}

#[derive(Debug)]
pub(crate) struct Shard<K, V> {
    map: RwLock<HashTable<Entry<K, V>>>,
    policy: Mutex<Policy>,
    reads: ReadBuffer,
    pub(crate) loads: Loads<K, V>,
}

/// What an insert did. Everything it took out of the cache is returned, so user
/// destructors run after the locks are released.
pub(crate) struct Inserted<K, V> {
    pub(crate) stored: bool,
    _removed: Vec<Entry<K, V>>,
    _replaced: Option<(K, V)>,
}

impl<K: Eq, V: Clone> Shard<K, V> {
    pub(crate) fn new(capacity: u64) -> Self {
        Self {
            map: RwLock::new(HashTable::new()),
            policy: Mutex::new(Policy::new(capacity)),
            reads: ReadBuffer::new(),
            loads: Loads::new(),
        }
    }

    pub(crate) fn lookup<Q>(&self, hash: u64, key: &Q, now: Nanos) -> Lookup<V>
    where
        K: Borrow<Q>,
        Q: Eq + ?Sized,
    {
        let map = self.read_map();
        let Some(entry) = map.find(hash, |e| e.key.borrow() == key) else {
            return Lookup::Missing;
        };
        if entry.is_expired(now) {
            return Lookup::Expired;
        }
        let (value, node, stale) = (entry.value.clone(), entry.node, entry.refresh_at <= now);
        drop(map);
        if self.reads.push(node, hash) {
            self.try_drain_reads();
        }
        if stale {
            Lookup::Stale(value)
        } else {
            Lookup::Fresh(value)
        }
    }

    pub(crate) fn insert(
        &self,
        hash: u64,
        key: K,
        value: V,
        weight: u64,
        expires_at: Nanos,
        refresh_at: Nanos,
    ) -> Inserted<K, V> {
        let mut map = self.write_map();
        let mut policy = self.lock_policy();
        self.drain_reads(&mut policy);
        let mut evicted = Vec::new();
        let mut removed = Vec::new();
        let mut replaced = None;
        let stored = match map.find_entry(hash, |e| e.key == key) {
            Ok(mut occupied) => {
                if policy.update(occupied.get().node, weight, &mut evicted) {
                    let entry = occupied.get_mut();
                    let old = std::mem::replace(&mut entry.value, value);
                    entry.expires_at = expires_at;
                    entry.refresh_at = refresh_at;
                    replaced = Some((key, old));
                    true
                } else {
                    removed.push(occupied.remove().0);
                    replaced = Some((key, value));
                    false
                }
            }
            Err(absent) => match policy.insert(hash, weight, &mut evicted) {
                Some(node) => {
                    let entry = Entry {
                        key,
                        value,
                        hash,
                        node,
                        expires_at,
                        refresh_at,
                    };
                    absent.into_table().insert_unique(hash, entry, |e| e.hash);
                    true
                }
                None => false,
            },
        };
        for Evicted { id, hash } in evicted {
            if let Ok(occupied) = map.find_entry(hash, |e| e.node == id) {
                removed.push(occupied.remove().0);
            }
        }
        Inserted {
            stored,
            _removed: removed,
            _replaced: replaced,
        }
    }

    /// Removes the key's entry if `remove` approves it.
    pub(crate) fn remove_if<Q>(
        &self,
        hash: u64,
        key: &Q,
        remove: impl FnOnce(&Entry<K, V>) -> bool,
    ) -> Option<Entry<K, V>>
    where
        K: Borrow<Q>,
        Q: Eq + ?Sized,
    {
        let mut map = self.write_map();
        let occupied = map.find_entry(hash, |e| e.key.borrow() == key).ok()?;
        if !remove(occupied.get()) {
            return None;
        }
        let (entry, _) = occupied.remove();
        self.lock_policy().remove(entry.node);
        Some(entry)
    }
}

impl<K, V> Shard<K, V> {
    /// Empties the shard and returns the old table so it drops after the locks.
    pub(crate) fn clear(&self) -> HashTable<Entry<K, V>> {
        let mut map = self.write_map();
        let mut policy = self.lock_policy();
        self.reads.drain(|_, _| {});
        policy.clear();
        std::mem::take(&mut *map)
    }

    #[cfg(test)]
    pub(crate) fn capacity(&self) -> u64 {
        self.lock_policy().capacity()
    }

    pub(crate) fn weight(&self) -> u64 {
        self.lock_policy().weight()
    }

    pub(crate) fn len(&self) -> usize {
        self.lock_policy().len()
    }

    fn try_drain_reads(&self) {
        let mut policy = match self.policy.try_lock() {
            Ok(policy) => policy,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return,
        };
        self.drain_reads(&mut policy);
    }

    fn drain_reads(&self, policy: &mut Policy) {
        self.reads.drain(|node, check| {
            // The low hash bits catch an id that was freed and reused by another key.
            if policy
                .hash_of(node)
                .is_some_and(|hash| hash as u32 == check)
            {
                policy.access(node);
            }
        });
    }

    // Locks are recovered after a panic elsewhere. Every mutation leaves the table
    // and policy consistent before calling code that could panic.
    fn read_map(&self) -> RwLockReadGuard<'_, HashTable<Entry<K, V>>> {
        self.map.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write_map(&self) -> RwLockWriteGuard<'_, HashTable<Entry<K, V>>> {
        self.map.write().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_policy(&self) -> MutexGuard<'_, Policy> {
        self.policy.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixed allocations of an empty shard: the smallest table and the initial sketch.
    const FIXED_BYTES: u64 = 2 * 1024;

    fn hash(key: u64) -> u64 {
        key.wrapping_mul(0x9E37_79B9_7F4A_7C15)
    }

    fn allocated<K, V>(shard: &Shard<K, V>) -> u64 {
        let table = shard.map.read().unwrap().allocation_size();
        let policy = shard.policy.lock().unwrap().allocation_size();
        (table + policy) as u64
    }

    #[test]
    fn allocations_stay_within_the_entry_overhead() {
        let shard: Shard<u64, u64> = Shard::new(u64::MAX);
        let overhead = entry_overhead::<u64, u64>();
        let mut worst = 0.0f64;
        for key in 1..=50_000u64 {
            assert!(
                shard
                    .insert(hash(key), key, key, overhead, NEVER, NEVER)
                    .stored
            );
            let used = allocated(&shard);
            assert!(
                used <= key * overhead + FIXED_BYTES,
                "{used} bytes for {key} entries of overhead {overhead}"
            );
            if key >= 1_000 {
                worst = worst.max(used as f64 / key as f64);
            }
        }
        // The bound is the worst case. Report how close the real peak came to it.
        println!("overhead {overhead} bytes per entry, measured peak {worst:.1}");
    }

    #[test]
    fn stale_read_records_are_ignored() {
        let shard: Shard<u64, u64> = Shard::new(1 << 20);
        shard.insert(hash(1), 1, 1, 100, NEVER, NEVER);
        assert_eq!(shard.lookup(hash(1), &1, 0), Lookup::Fresh(1));
        assert!(shard.remove_if(hash(1), &1, |_| true).is_some());
        shard.insert(hash(2), 2, 2, 100, NEVER, NEVER);
        // The pending record names the freed node, now reused by key 2 with another hash.
        let mut policy = shard.lock_policy();
        shard.drain_reads(&mut policy);
        assert_eq!(policy.len(), 1);
    }
}
