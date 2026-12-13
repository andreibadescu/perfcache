//! One lock-protected part of the cache: a hash table, its eviction policy and a
//! read buffer.

use std::borrow::Borrow;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{
    Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard, TryLockError,
};

use hashbrown::HashTable;
use perfcache_core::policy::{Evicted, NodeId};
use perfcache_core::{FrequencySketch, Policy};

use crate::buffer::{READ_BUFFER_SIZE, ReadBuffer};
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

#[derive(Debug)]
pub(crate) struct Shard<K, V> {
    map: RwLock<HashTable<Entry<K, V>>>,
    policy: Mutex<Policy>,
    reads: ReadBuffer,
    pub(crate) loads: Loads<K, V>,
    /// This shard's share of the capacity, for its entries and its structures.
    budget: u64,
    /// How many entries the table holds before it must grow, without removed ones.
    /// Changed only under the table's write lock.
    slots: AtomicUsize,
}

/// Bytes the table and policy allocate, whatever they hold.
fn structure<K, V>(map: &HashTable<Entry<K, V>>, policy: &Policy) -> u64 {
    (map.allocation_size() + policy.allocation_size()) as u64
}

/// Moves evicted entries out of the table into `removed`, so they drop later.
fn take_evicted<K, V>(
    map: &mut HashTable<Entry<K, V>>,
    evicted: &[Evicted],
    removed: &mut Vec<Entry<K, V>>,
) {
    for Evicted { id, hash } in evicted {
        if let Ok(occupied) = map.find_entry(*hash, |e| e.node == *id) {
            removed.push(occupied.remove().0);
        }
    }
}

/// Bytes of table and policy each entry needs at the least, with the table full.
fn least_structure_per_entry<K, V>() -> u64 {
    // A full table has 8/7 slots per entry, each with a control byte.
    let table = (size_of::<Entry<K, V>>() + 1) * 8 / 7;
    (table + Policy::NODE_BYTES + size_of::<NodeId>() + FrequencySketch::BYTES_PER_ENTRY) as u64
}

/// The policy's capacity: what the structures leave of the budget, but no more than
/// the entries could ever use once the structures have grown for them. Without
/// that cap a filling shard would size its window and protected segments for room
/// the structures will take back, and keys read only while it fills would sit in an
/// oversized window instead of reaching the protected segment.
fn entry_capacity<K, V>(budget: u64, map: &HashTable<Entry<K, V>>, policy: &Policy) -> u64 {
    let left = budget.saturating_sub(structure(map, policy));
    let Some(average) = policy.weight().checked_div(policy.len() as u64) else {
        return left;
    };
    let most = u128::from(budget) * u128::from(average)
        / u128::from(average + least_structure_per_entry::<K, V>());
    left.min(u64::try_from(most).unwrap_or(u64::MAX))
}

/// Sets the policy's capacity for the current structures and entries, evicting
/// until the entries fit. Call it after anything that can grow the table or the policy.
fn fit<K, V>(
    budget: u64,
    map: &mut HashTable<Entry<K, V>>,
    policy: &mut Policy,
    evicted: &mut Vec<Evicted>,
    removed: &mut Vec<Entry<K, V>>,
) {
    let start = evicted.len();
    policy.set_capacity(entry_capacity(budget, map, policy), evicted);
    take_evicted(map, &evicted[start..], removed);
}

/// Makes sure the table can take one more entry, growing only when the live entries
/// need it and the budget can pay for it.
///
/// hashbrown doubles a table whose free slots are used up unless at most half of it
/// is live, and removed entries use up free slots. While the live entries plus an
/// eighth still fit, the table is rebuilt at its size instead, which clears them. A
/// larger table, and the policy reserved to match it, must fit in the budget with
/// the entries; if not, the policy's next victims are evicted until the live entries
/// fit the current size. The structures therefore only grow when affordable.
fn reserve_one<K, V>(
    budget: u64,
    slots: &mut usize,
    map: &mut HashTable<Entry<K, V>>,
    policy: &mut Policy,
    evicted: &mut Vec<Evicted>,
    removed: &mut Vec<Entry<K, V>>,
) -> bool {
    if map.len() < map.capacity() {
        return true;
    }
    let needed = |live: usize| live + live / 8 + 1;
    if needed(map.len()) > *slots && grow_affordable(budget, *slots, map, policy) {
        let fresh = HashTable::<Entry<K, V>>::with_capacity(needed(map.len()));
        let grown = fresh.capacity();
        rebuild(map, fresh);
        policy.reserve(grown + 1);
        *slots = grown;
        return true;
    }
    if *slots == 0 {
        // Not even a first table fits the budget.
        return false;
    }
    while !map.is_empty() && needed(map.len()) > *slots {
        let start = evicted.len();
        policy.evict_one(evicted);
        take_evicted(map, &evicted[start..], removed);
    }
    rebuild(map, HashTable::with_capacity(*slots));
    true
}

/// Whether the budget can pay for the table to grow, checked before allocating.
///
/// The live entries plus an eighth need at most 9/7 of the current slots, so the
/// buckets double and the new table allocates at most twice the current one, or
/// a first table of at most 8 buckets. The policy is reserved for the doubled slots.
fn grow_affordable<K, V>(
    budget: u64,
    slots: usize,
    map: &HashTable<Entry<K, V>>,
    policy: &Policy,
) -> bool {
    let current = map.allocation_size() as u64;
    // A first table has at most 8 buckets, each with a control byte, plus a group.
    let first = (8 * (size_of::<Entry<K, V>>() + 1) + 16) as u64;
    let table = if current == 0 { first } else { 2 * current };
    let grown_slots = (2 * slots).max(slots + 8);
    let after = table + policy.allocation_for(grown_slots + 1) as u64;
    policy.weight() + after <= budget
}

fn rebuild<K, V>(map: &mut HashTable<Entry<K, V>>, mut fresh: HashTable<Entry<K, V>>) {
    for entry in map.drain() {
        fresh.insert_unique(entry.hash, entry, |e| e.hash);
    }
    *map = fresh;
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
        // One read record per 256 bytes of budget, between 4 and 256, so a small
        // shard can afford its buffer. The buffer's bytes come out of the budget.
        let slots = usize::try_from(capacity / 256)
            .unwrap_or(READ_BUFFER_SIZE)
            .clamp(4, READ_BUFFER_SIZE);
        let reads = ReadBuffer::new(slots);
        let budget = capacity.saturating_sub(reads.allocation_size() as u64);
        let map = HashTable::new();
        let mut policy = Policy::new(budget);
        policy.set_capacity(
            budget.saturating_sub(structure(&map, &policy)),
            &mut Vec::new(),
        );
        Self {
            map: RwLock::new(map),
            policy: Mutex::new(policy),
            reads,
            loads: Loads::new(),
            budget,
            slots: AtomicUsize::new(0),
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
        let (map, policy) = (&mut *map, &mut *policy);
        let kept = if let Ok(mut occupied) = map.find_entry(hash, |e| e.key == key) {
            let node = occupied.get().node;
            if policy.update(node, weight, &mut evicted) {
                let entry = occupied.get_mut();
                let old = std::mem::replace(&mut entry.value, value);
                entry.expires_at = expires_at;
                entry.refresh_at = refresh_at;
                replaced = Some((key, old));
                Some(node)
            } else {
                removed.push(occupied.remove().0);
                replaced = Some((key, value));
                None
            }
        } else if let Some(node) = policy.insert(hash, weight, &mut evicted) {
            take_evicted(map, &evicted, &mut removed);
            let before = evicted.len();
            let mut slots = self.slots.load(Ordering::Relaxed);
            let room = reserve_one(
                self.budget,
                &mut slots,
                map,
                policy,
                &mut evicted,
                &mut removed,
            );
            self.slots.store(slots, Ordering::Relaxed);
            if !room {
                policy.remove(node);
            }
            if !room || evicted[before..].iter().any(|e| e.id == node) {
                replaced = Some((key, value));
                None
            } else {
                let entry = Entry {
                    key,
                    value,
                    hash,
                    node,
                    expires_at,
                    refresh_at,
                };
                map.insert_unique(hash, entry, |e| e.hash);
                Some(node)
            }
        } else {
            replaced = Some((key, value));
            None
        };
        take_evicted(map, &evicted, &mut removed);
        // The write may have grown the policy or the table, which leaves less of the
        // capacity for entries, possibly not enough for this one.
        let before = evicted.len();
        fit(self.budget, map, policy, &mut evicted, &mut removed);
        let stored = kept.is_some_and(|node| evicted[before..].iter().all(|e| e.id != node));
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
        let old = std::mem::take(&mut *map);
        self.slots.store(0, Ordering::Relaxed);
        let capacity = self.budget.saturating_sub(structure(&map, &policy));
        policy.set_capacity(capacity, &mut Vec::new());
        old
    }

    /// This shard's share of the capacity, read buffer included.
    #[cfg(test)]
    pub(crate) fn budget(&self) -> u64 {
        self.budget + self.reads.allocation_size() as u64
    }

    pub(crate) fn weight(&self) -> u64 {
        self.lock_policy().weight()
    }

    pub(crate) fn memory_used(&self) -> u64 {
        let map = self.read_map();
        let policy = self.lock_policy();
        policy.weight() + structure(&map, &policy) + self.reads.allocation_size() as u64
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

    #[expect(
        clippy::cast_possible_truncation,
        reason = "read records keep the hash's low 32 bits"
    )]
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

    fn hash(key: u64) -> u64 {
        key.wrapping_mul(0x9E37_79B9_7F4A_7C15)
    }

    fn allocated<K, V>(shard: &Shard<K, V>) -> u64 {
        let table = shard.map.read().unwrap().allocation_size();
        let policy = shard.policy.lock().unwrap().allocation_size();
        (table + policy) as u64
    }

    /// What the shard really allocates: entry weights plus its table and policy.
    fn used(shard: &Shard<u64, u64>) -> u64 {
        shard.weight() + allocated(shard)
    }

    #[test]
    fn memory_stays_under_the_capacity_under_churn() {
        for capacity in [1u64 << 20, 16 << 20] {
            let shard: Shard<u64, u64> = Shard::new(capacity);
            let writes = capacity / 16 * 20 / 8;
            for key in 1..=writes {
                let _ = shard.insert(hash(key), key, key, 16, NEVER, NEVER);
                if key % 1_000 == 0 {
                    let used = used(&shard);
                    assert!(
                        used <= capacity,
                        "capacity {capacity}, write {key}: {used} bytes"
                    );
                }
            }
            assert!(shard.len() > 0);
        }
    }

    #[test]
    fn table_stops_growing_at_steady_state() {
        let capacity = 4 << 20;
        let shard: Shard<u64, u64> = Shard::new(capacity);
        // Enough writes to fill the capacity 2 and 20 times over, counting the structures.
        let per_capacity = capacity / 64;
        let mut after_two = 0;
        for key in 1..=per_capacity * 20 {
            let _ = shard.insert(hash(key), key, key, 16, NEVER, NEVER);
            if key == per_capacity * 2 {
                after_two = shard.map.read().unwrap().allocation_size();
            }
        }
        assert_eq!(shard.map.read().unwrap().allocation_size(), after_two);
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
