//! The L1 cache handle and its builder.

use std::borrow::Borrow;
use std::error::Error;
use std::fmt;
use std::hash::{BuildHasher, Hash, RandomState};
use std::marker::PhantomData;
use std::num::NonZero;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::sync::watch;

use crate::clock::{Clock, SystemClock, nanos};
use crate::error::LoadError;
use crate::load::{self, Claim, Outcome};
use crate::shard::{Lookup, NEVER, Nanos, Shard};
use crate::weigh::Weigh;

/// Default shard counts never leave a shard smaller than this many bytes.
const MIN_SHARD_CAPACITY: u64 = 64 * 1024;
const SHARDS_PER_CPU: usize = 4;

/// Configures and builds a [`Cache`].
pub struct CacheBuilder<K, V, S = RandomState> {
    capacity: u64,
    time_to_live: Option<Duration>,
    refresh_after: Option<Duration>,
    shards: Option<usize>,
    clock: Arc<dyn Clock>,
    hasher: S,
    types: PhantomData<fn() -> (K, V)>,
}

impl<K, V, S> fmt::Debug for CacheBuilder<K, V, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CacheBuilder")
            .field("capacity", &self.capacity)
            .field("time_to_live", &self.time_to_live)
            .field("refresh_after", &self.refresh_after)
            .field("shards", &self.shards)
            .finish_non_exhaustive()
    }
}

impl<K, V> CacheBuilder<K, V> {
    /// Starts a cache that holds at most `capacity` bytes of entry weight.
    #[must_use]
    pub fn new(capacity: u64) -> Self {
        Self {
            capacity,
            time_to_live: None,
            refresh_after: None,
            shards: None,
            clock: Arc::new(SystemClock::new()),
            hasher: RandomState::new(),
            types: PhantomData,
        }
    }
}

impl<K, V, S> CacheBuilder<K, V, S> {
    /// Sets how long entries stay readable after they are written. The default is
    /// no expiry. [`Cache::insert_with_ttl`] overrides it per entry.
    #[must_use]
    pub fn time_to_live(mut self, ttl: Duration) -> Self {
        self.time_to_live = Some(ttl);
        self
    }

    /// Sets how long after a write an entry becomes stale. The default is never.
    ///
    /// [`Cache::get_or_load`] returns a stale value at once and refreshes it in the
    /// background, once. Reads keep getting the stale value until the refresh
    /// finishes or the entry expires. A refresh time at or after the time to live
    /// has no effect.
    #[must_use]
    pub fn refresh_after(mut self, after: Duration) -> Self {
        self.refresh_after = Some(after);
        self
    }

    /// Sets the number of shards, rounded up to a power of two.
    ///
    /// The default is 4 per CPU, rounded up to a power of two, reduced so each shard
    /// gets at least 64 KiB. A requested count is reduced the same way. Each shard
    /// holds an equal share of the capacity, which also caps the weight of a single
    /// entry.
    #[must_use]
    pub fn shards(mut self, shards: usize) -> Self {
        self.shards = Some(shards.max(1).next_power_of_two());
        self
    }

    /// Replaces the clock used for expiry, for example with a
    /// [`ManualClock`](crate::ManualClock) in tests.
    #[must_use]
    pub fn clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = clock;
        self
    }

    /// Replaces the hasher used for sharding, lookups and frequency counts.
    #[must_use]
    pub fn hasher<T>(self, hasher: T) -> CacheBuilder<K, V, T> {
        CacheBuilder {
            capacity: self.capacity,
            time_to_live: self.time_to_live,
            refresh_after: self.refresh_after,
            shards: self.shards,
            clock: self.clock,
            hasher,
            types: PhantomData,
        }
    }

    /// Builds the cache.
    #[must_use]
    pub fn build(self) -> Cache<K, V, S>
    where
        K: Eq,
        V: Clone,
    {
        let count = self.shards.map_or_else(
            || default_shards(self.capacity),
            |count| count.min(most_shards(self.capacity)),
        );
        let base = self.capacity / count as u64;
        let extra = self.capacity % count as u64;
        let shards = (0..count as u64)
            .map(|i| Shard::new(base + u64::from(i < extra)))
            .collect();
        Cache {
            inner: Arc::new(Inner {
                shards,
                shard_mask: count - 1,
                hasher: self.hasher,
                clock: self.clock,
                capacity: self.capacity,
                time_to_live: self.time_to_live,
                refresh_after: self.refresh_after,
                next_load: AtomicU64::new(0),
            }),
        }
    }
}

fn default_shards(capacity: u64) -> usize {
    let cpus = std::thread::available_parallelism().map_or(1, NonZero::get);
    let by_cpu = (cpus * SHARDS_PER_CPU).next_power_of_two();
    by_cpu.min(most_shards(capacity))
}

/// The most shards that each get 64 KiB, a power of two and at least one.
fn most_shards(capacity: u64) -> usize {
    let fit = (capacity / MIN_SHARD_CAPACITY).max(1);
    usize::try_from(1u64 << fit.ilog2()).unwrap_or(usize::MAX)
}

/// What a loader given to [`Cache::get_or_load_with`] wants done with its value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loaded<V> {
    /// Cache the value with the cache's time to live and refresh settings.
    Insert(V),
    /// Return the value without caching it.
    Skip(V),
}

/// A bounded, concurrent in-process cache with W-TinyLFU eviction.
///
/// Cloning is cheap and every clone shares the same entries. Capacity is in bytes:
/// it bounds the entries' weights, their key's and value's [`Weigh`] lengths, plus
/// what the cache's own tables and eviction policy allocate (see
/// [`Cache::memory_used`]).
pub struct Cache<K, V, S = RandomState> {
    inner: Arc<Inner<K, V, S>>,
}

struct Inner<K, V, S> {
    shards: Box<[Shard<K, V>]>,
    shard_mask: usize,
    hasher: S,
    clock: Arc<dyn Clock>,
    capacity: u64,
    time_to_live: Option<Duration>,
    refresh_after: Option<Duration>,
    next_load: AtomicU64,
}

impl<K, V, S> Clone for Cache<K, V, S> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<K, V, S> fmt::Debug for Cache<K, V, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cache")
            .field("capacity", &self.inner.capacity)
            .field("shards", &self.inner.shards.len())
            .finish_non_exhaustive()
    }
}

impl<K, V> Cache<K, V> {
    /// Starts building a cache that holds at most `capacity` bytes of entry weight.
    #[must_use]
    pub fn builder(capacity: u64) -> CacheBuilder<K, V> {
        CacheBuilder::new(capacity)
    }
}

impl<K, V, S> Cache<K, V, S>
where
    K: Hash + Eq + Weigh,
    V: Clone + Weigh,
    S: BuildHasher,
{
    /// Returns a clone of the key's value, or `None` if it is absent or expired.
    /// An expired entry is removed.
    pub fn get<Q>(&self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let hash = self.hash(key);
        self.get_live(hash, key)
    }

    /// Stores a value, replacing any previous value for the key.
    ///
    /// Returns `false` if the entry was not kept: it is heavier than a shard's
    /// capacity, or the eviction policy rated it less popular than the entry it
    /// would replace. In both cases any previous value for the key is removed.
    ///
    /// The entry expires after the cache's time to live, if one is set.
    pub fn insert(&self, key: K, value: V) -> bool {
        self.insert_with_deadline(key, value, self.deadline(self.inner.time_to_live))
    }

    /// Stores a value that expires `ttl` after now, like [`Cache::insert`].
    pub fn insert_with_ttl(&self, key: K, value: V, ttl: Duration) -> bool {
        self.insert_with_deadline(key, value, self.deadline(Some(ttl)))
    }

    /// Returns the key's value, loading and caching it on a miss.
    ///
    /// At most one loader runs per key at a time. Callers that miss while a load is
    /// running wait for it and receive its value or its error. A failed load is not
    /// cached, so the next call runs the loader again. If the loading caller is
    /// cancelled, a waiting caller takes over the load.
    ///
    /// A stale entry (see [`CacheBuilder::refresh_after`]) is returned at once, and
    /// the first caller to see it starts one background refresh on the current Tokio
    /// runtime. Outside a Tokio runtime stale values are served until they expire.
    ///
    /// # Errors
    ///
    /// Returns the loader's error, shared with every caller that waited for it.
    pub async fn get_or_load<F, Fut, E>(&self, key: K, load: F) -> Result<V, LoadError>
    where
        K: Clone + Send + Sync + 'static,
        V: Send + Sync + 'static,
        S: Send + Sync + 'static,
        F: FnOnce(K) -> Fut + Send + 'static,
        Fut: Future<Output = Result<V, E>> + Send + 'static,
        E: Into<Box<dyn Error + Send + Sync>> + 'static,
    {
        let load = move |key| {
            let loading = load(key);
            async move { loading.await.map(Loaded::Insert) }
        };
        self.get_or_load_with(key, load).await
    }

    /// Like [`Cache::get_or_load`], but the loader decides whether its value is
    /// cached. A loader that caches the value itself, for example under its own
    /// lock, returns [`Loaded::Skip`].
    ///
    /// # Errors
    ///
    /// Returns the loader's error, shared with every caller that waited for it.
    pub async fn get_or_load_with<F, Fut, E>(&self, key: K, load: F) -> Result<V, LoadError>
    where
        K: Clone + Send + Sync + 'static,
        V: Send + Sync + 'static,
        S: Send + Sync + 'static,
        F: FnOnce(K) -> Fut + Send + 'static,
        Fut: Future<Output = Result<Loaded<V>, E>> + Send + 'static,
        E: Into<Box<dyn Error + Send + Sync>> + 'static,
    {
        self.load_or_refresh(key, move |key, _refresh| load(key))
            .await
    }

    /// [`Cache::get_or_load_with`] for a loader told whether it refreshes a stale
    /// entry (`true`) or loads a missing one (`false`).
    pub(crate) async fn load_or_refresh<F, Fut, E>(&self, key: K, load: F) -> Result<V, LoadError>
    where
        K: Clone + Send + Sync + 'static,
        V: Send + Sync + 'static,
        S: Send + Sync + 'static,
        F: FnOnce(K, bool) -> Fut + Send + 'static,
        Fut: Future<Output = Result<Loaded<V>, E>> + Send + 'static,
        E: Into<Box<dyn Error + Send + Sync>> + 'static,
    {
        let hash = self.hash(&key);
        let mut load = Some(load);
        loop {
            match self.lookup_live(hash, &key) {
                Lookup::Fresh(value) => return Ok(value),
                Lookup::Stale(value) => {
                    if let Some(load) = load.take() {
                        self.refresh_in_background(hash, &key, move |key| load(key, true));
                    }
                    return Ok(value);
                }
                Lookup::Expired | Lookup::Missing => {}
            }
            let id = self.inner.next_load.fetch_add(1, Ordering::Relaxed);
            let check = || self.get_live(hash, &key);
            match self
                .shard(hash)
                .loads
                .claim(hash, &key, id, check, || key.clone())
            {
                Err(value) => return Ok(value),
                Ok(Claim::Wait(result)) => {
                    if let Some(outcome) = load::wait(result).await {
                        return outcome;
                    }
                }
                Ok(Claim::Lead { id, sender }) => {
                    let leader = Leader::new(self.clone(), hash, id, sender);
                    // A caller leads at most once, because leading always returns.
                    let Some(load) = load.take() else {
                        unreachable!()
                    };
                    return leader.run(key, move |key| load(key, false)).await;
                }
            }
        }
    }

    /// Removes the key's entry if `remove` approves its value, and returns the value.
    pub fn remove_if<Q>(&self, key: &Q, remove: impl FnOnce(&V) -> bool) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let hash = self.hash(key);
        self.shard(hash)
            .remove_if(hash, key, |entry| remove(&entry.value))
            .map(|entry| entry.value)
    }

    /// Removes the key's entry and returns its value.
    pub fn remove<Q>(&self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let hash = self.hash(key);
        self.shard(hash)
            .remove_if(hash, key, |_| true)
            .map(|entry| entry.value)
    }

    /// Removes every entry.
    pub fn clear(&self) {
        for shard in &self.inner.shards {
            drop(shard.clear());
        }
    }

    /// Returns the weight an entry with this key and value would have: its key's
    /// and value's [`Weigh`] lengths. Its table slot and policy node are counted in
    /// [`Cache::memory_used`] as the cache allocates them.
    pub fn entry_weight(&self, key: &K, value: &V) -> u64 {
        (key.weigh() as u64).saturating_add(value.weigh() as u64)
    }

    /// Starts one refresh of a stale key, unless a load for it is already running.
    fn refresh_in_background<F, Fut, E>(&self, hash: u64, key: &K, load: F)
    where
        K: Clone + Send + Sync + 'static,
        V: Send + Sync + 'static,
        S: Send + Sync + 'static,
        F: FnOnce(K) -> Fut + Send + 'static,
        Fut: Future<Output = Result<Loaded<V>, E>> + Send + 'static,
        E: Into<Box<dyn Error + Send + Sync>> + 'static,
    {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let id = self.inner.next_load.fetch_add(1, Ordering::Relaxed);
        let Some(sender) = self.shard(hash).loads.start(hash, key, id) else {
            return;
        };
        let leader = Leader::new(self.clone(), hash, id, sender);
        let key = key.clone();
        runtime.spawn(async move {
            // A failed refresh keeps the stale value. The next stale read retries.
            let _ = leader.run(key, load).await;
        });
    }

    /// Looks the key up, removing it if expired.
    fn lookup_live<Q>(&self, hash: u64, key: &Q) -> Lookup<V>
    where
        K: Borrow<Q>,
        Q: Eq + ?Sized,
    {
        let now = self.now();
        let found = self.shard(hash).lookup(hash, key, now);
        if matches!(found, Lookup::Expired) {
            self.remove_expired(hash, key, now);
        }
        found
    }

    /// Returns the value if present and not expired, removing it if expired.
    fn get_live<Q>(&self, hash: u64, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
        Q: Eq + ?Sized,
    {
        match self.lookup_live(hash, key) {
            Lookup::Fresh(value) | Lookup::Stale(value) => Some(value),
            Lookup::Expired | Lookup::Missing => None,
        }
    }

    /// Stores a value with the given expiry and the configured refresh time.
    fn insert_with_deadline(&self, key: K, value: V, expires_at: Nanos) -> bool {
        let refresh_at = self.deadline(self.inner.refresh_after).min(expires_at);
        self.insert_at(key, value, expires_at, refresh_at)
    }

    fn remove_expired<Q>(&self, hash: u64, key: &Q, now: Nanos)
    where
        K: Borrow<Q>,
        Q: Eq + ?Sized,
    {
        // Another thread may have written a fresh value since the lookup.
        drop(
            self.shard(hash)
                .remove_if(hash, key, |entry| entry.is_expired(now)),
        );
    }

    fn deadline(&self, after: Option<Duration>) -> Nanos {
        after.map_or(NEVER, |after| self.now().saturating_add(nanos(after)))
    }

    fn insert_at(&self, key: K, value: V, expires_at: Nanos, refresh_at: Nanos) -> bool {
        let hash = self.hash(&key);
        let weight = self.entry_weight(&key, &value);
        self.shard(hash)
            .insert(hash, key, value, weight, expires_at, refresh_at)
            .stored
    }

    fn hash<Q: Hash + ?Sized>(&self, key: &Q) -> u64 {
        self.inner.hasher.hash_one(key)
    }

    fn now(&self) -> Nanos {
        nanos(self.inner.clock.now())
    }
}

impl<K, V, S> Cache<K, V, S> {
    /// Returns the total weight of the entries held.
    pub fn weighted_size(&self) -> u64 {
        self.inner.shards.iter().map(Shard::weight).sum()
    }

    /// Returns the bytes the cache uses: the entries' weights plus what its tables,
    /// eviction policy and read buffers allocate. It stays within the capacity,
    /// except briefly while a table is rebuilt. Each shard's fixed header and
    /// loads in progress are not counted.
    pub fn memory_used(&self) -> u64 {
        self.inner.shards.iter().map(Shard::memory_used).sum()
    }

    /// Returns the number of entries held.
    pub fn entry_count(&self) -> usize {
        self.inner.shards.iter().map(Shard::len).sum()
    }

    /// Returns the configured capacity in bytes.
    #[must_use]
    pub fn capacity(&self) -> u64 {
        self.inner.capacity
    }

    /// Returns the number of shards.
    #[must_use]
    pub fn shard_count(&self) -> usize {
        self.inner.shards.len()
    }

    fn shard(&self, hash: u64) -> &Shard<K, V> {
        // The table uses the low bits and the tag the top bits, so shard by the middle.
        &self.inner.shards[(hash >> 32) as usize & self.inner.shard_mask]
    }
}

/// Owns a running load. Dropping it before the load finishes, for example when
/// the loading task is cancelled or panics, releases the key so waiters retry.
struct Leader<K, V, S> {
    cache: Cache<K, V, S>,
    hash: u64,
    id: u64,
    sender: watch::Sender<Outcome<V>>,
}

impl<K, V, S> Leader<K, V, S>
where
    K: Hash + Eq + Weigh,
    V: Clone + Weigh,
    S: BuildHasher,
{
    fn new(cache: Cache<K, V, S>, hash: u64, id: u64, sender: watch::Sender<Outcome<V>>) -> Self {
        Self {
            cache,
            hash,
            id,
            sender,
        }
    }

    /// Runs the loader, caches a value, then releases the key and publishes the
    /// result. Callers arriving after the release find the value in the cache.
    async fn run<F, Fut, E>(self, key: K, load: F) -> Result<V, LoadError>
    where
        K: Clone,
        F: FnOnce(K) -> Fut,
        Fut: Future<Output = Result<Loaded<V>, E>>,
        E: Into<Box<dyn Error + Send + Sync>>,
    {
        let outcome = match load(key.clone()).await {
            Ok(Loaded::Insert(value)) => {
                self.cache.insert(key, value.clone());
                Ok(value)
            }
            Ok(Loaded::Skip(value)) => Ok(value),
            Err(error) => Err(LoadError::new(error)),
        };
        self.cache
            .shard(self.hash)
            .loads
            .release(self.hash, self.id);
        self.sender.send_replace(Some(outcome.clone()));
        outcome
    }
}

impl<K, V, S> Drop for Leader<K, V, S> {
    fn drop(&mut self) {
        self.cache
            .shard(self.hash)
            .loads
            .release(self.hash, self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cache(capacity: u64) -> Cache<u64, Vec<u8>> {
        Cache::builder(capacity).shards(1).build()
    }

    #[test]
    fn stores_replaces_and_removes() {
        let cache = cache(1 << 20);
        assert!(cache.insert(1, vec![1; 10]));
        assert_eq!(cache.get(&1), Some(vec![1; 10]));
        assert!(cache.insert(1, vec![2; 20]));
        assert_eq!(cache.get(&1), Some(vec![2; 20]));
        assert_eq!(cache.entry_count(), 1);
        assert_eq!(cache.weighted_size(), cache.entry_weight(&1, &vec![2; 20]));
        assert_eq!(cache.remove(&1), Some(vec![2; 20]));
        assert_eq!(cache.get(&1), None);
        assert_eq!(cache.remove(&1), None);
        assert_eq!(cache.weighted_size(), 0);
    }

    #[test]
    fn looks_up_by_borrowed_key() {
        let cache: Cache<String, String> = Cache::builder(1 << 20).build();
        cache.insert("k".to_owned(), "v".to_owned());
        assert_eq!(cache.get("k").as_deref(), Some("v"));
        assert_eq!(cache.remove("k").as_deref(), Some("v"));
    }

    #[test]
    fn refuses_entries_heavier_than_a_shard() {
        // The shard's own table and sketch take part of the capacity too.
        let cache = cache(8 * 1024);
        let small = vec![0; 10];
        assert!(cache.insert(1, small));
        let heavy = vec![0; 8 * 1024];
        assert!(!cache.insert(2, heavy.clone()));
        assert!(!cache.insert(1, heavy));
        assert_eq!(
            cache.get(&1),
            None,
            "a refused replacement removes the old value"
        );
        assert_eq!(cache.weighted_size(), 0);
    }

    #[test]
    fn clear_removes_everything() {
        let cache = cache(1 << 20);
        for key in 0..100 {
            cache.insert(key, vec![0; 8]);
        }
        cache.clear();
        assert_eq!(cache.entry_count(), 0);
        assert_eq!(cache.weighted_size(), 0);
        assert!(cache.insert(5, vec![0; 8]));
    }

    #[test]
    fn weight_counts_key_and_value_and_memory_adds_the_structures() {
        let cache = cache(1 << 20);
        assert_eq!(cache.entry_weight(&1, &vec![0; 100]), 8 + 100);
        cache.insert(1, vec![0; 100]);
        assert_eq!(cache.weighted_size(), 108);
        assert!(cache.memory_used() > cache.weighted_size());
        assert!(cache.memory_used() <= cache.capacity());
    }

    #[test]
    fn shard_count_respects_capacity_and_cpus() {
        assert_eq!(default_shards(0), 1);
        assert_eq!(default_shards(MIN_SHARD_CAPACITY * 3), 2);
        let cpus = std::thread::available_parallelism().map_or(1, NonZero::get);
        assert_eq!(
            default_shards(u64::MAX),
            (cpus * SHARDS_PER_CPU).next_power_of_two()
        );
        let cache: Cache<u64, u64> = Cache::builder(10_000).shards(5).build();
        assert_eq!(
            cache.shard_count(),
            1,
            "a requested count is capped at 64 KiB per shard"
        );
        let total: u64 = cache.inner.shards.iter().map(Shard::budget).sum();
        assert_eq!(total, 10_000);
    }

    #[test]
    fn small_capacities_stay_within_bounds() {
        for capacity in [256u64, 1024, 4096, 16 * 1024, 64 * 1024] {
            for shards in [None, Some(64)] {
                let builder = Cache::<u64, Vec<u8>>::builder(capacity);
                let cache = match shards {
                    Some(count) => builder.shards(count).build(),
                    None => builder.build(),
                };
                let used = cache.memory_used();
                assert!(
                    used <= capacity,
                    "{capacity} bytes, {shards:?} shards: {used} when empty"
                );
                for key in 0..1_000 {
                    cache.insert(key, vec![0; 50]);
                    let used = cache.memory_used();
                    assert!(
                        used <= capacity,
                        "{capacity} bytes, {shards:?} shards: {used} after {key}"
                    );
                }
            }
        }
    }

    #[test]
    fn requested_shards_are_capped_for_small_capacities() {
        let cache: Cache<u64, u64> = Cache::builder(128 * 1024).shards(64).build();
        assert_eq!(cache.shard_count(), 2);
    }

    #[test]
    fn read_buffers_are_counted() {
        let cache: Cache<u64, u64> = Cache::builder(1 << 20).shards(16).build();
        assert_eq!(cache.shard_count(), 16);
        let buffers = 16 * 256 * size_of::<u64>() as u64;
        let used = cache.memory_used();
        assert!(
            used >= buffers,
            "{used} bytes used, read buffers alone take {buffers}"
        );
        assert!(used <= cache.capacity());
    }
}
