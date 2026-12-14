//! Keeps L1 consistent with L2 when invalidations race fetches and writes.
//!
//! A fetch or write registers the key first. An invalidation for a registered key
//! records its version, and the result is cached only if its version is higher
//! than every invalidation seen meanwhile. Resets and reconnects bump a
//! generation, so results from before them are never cached.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::cache::Cache;
use crate::weigh::Weigh;

/// An L1 value with the L2 version it was written with. Local values cached during
/// an outage have version 0, so any invalidation removes them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Versioned {
    pub(crate) value: Arc<[u8]>,
    pub(crate) version: u64,
}

impl Weigh for Versioned {
    fn weigh(&self) -> usize {
        self.value.len() + size_of::<u64>()
    }
}

pub(crate) type L1 = Cache<Arc<[u8]>, Versioned>;

#[derive(Debug, Default)]
struct Fetch {
    active: usize,
    max_invalidated: u64,
}

#[derive(Debug, Default)]
struct State {
    fetching: HashMap<Arc<[u8]>, Fetch>,
    generation: u64,
}

#[derive(Debug, Default)]
pub(crate) struct Coherence {
    state: Mutex<State>,
}

impl Coherence {
    /// Registers a fetch or write of `key`.
    pub(crate) fn begin(&self, key: &Arc<[u8]>) -> u64 {
        let mut state = self.lock();
        state.fetching.entry(key.clone()).or_default().active += 1;
        state.generation
    }

    /// Ends a registration. Caches `value` if nothing newer was seen meanwhile.
    pub(crate) fn finish(
        &self,
        l1: &L1,
        key: &Arc<[u8]>,
        generation: u64,
        value: Option<(&Versioned, Option<Duration>)>,
    ) -> bool {
        self.settle(l1, key, generation, value, None)
    }

    /// Ends a registration like [`Coherence::finish`]. With `replace`, the value
    /// also replaces a cached copy at exactly that version, as long as no
    /// invalidation arrived meanwhile: a later one still removes it.
    fn settle(
        &self,
        l1: &L1,
        key: &Arc<[u8]>,
        generation: u64,
        value: Option<(&Versioned, Option<Duration>)>,
        replace: Option<u64>,
    ) -> bool {
        let mut state = self.lock();
        let current = state.generation;
        let Some(fetch) = state.fetching.get_mut(key) else {
            return false;
        };
        let max_invalidated = fetch.max_invalidated;
        fetch.active -= 1;
        if fetch.active == 0 {
            state.fetching.remove(key);
        }
        let Some((value, ttl)) = value else {
            return false;
        };
        // An invalidation at version v announces the value written at v, so a fetched
        // value at v or later is current.
        let newer = if value.version == 0 {
            max_invalidated == 0
        } else {
            value.version >= max_invalidated
        };
        let fresh = generation == current
            && newer
            && l1.get(key).is_none_or(|cached| {
                replace == Some(cached.version)
                    || cached.version < value.version
                    || (cached.version, value.version) == (0, 0)
            });
        if fresh {
            match ttl {
                Some(ttl) => l1.insert_with_ttl(key.clone(), value.clone(), ttl),
                None => l1.insert(key.clone(), value.clone()),
            };
        }
        fresh
    }

    /// Applies an invalidation: removes older L1 copies and records the version for
    /// a fetch in flight.
    pub(crate) fn invalidate(&self, l1: &L1, key: &[u8], version: u64) {
        let mut state = self.lock();
        if let Some(fetch) = state.fetching.get_mut(key) {
            fetch.max_invalidated = fetch.max_invalidated.max(version);
        }
        l1.remove_if(key, |cached| cached.version < version);
    }

    /// Clears L1 and makes every fetch in flight discard its result.
    pub(crate) fn reset(&self, l1: &L1) {
        let mut state = self.lock();
        state.generation += 1;
        l1.clear();
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A registered fetch or write. Dropping it unfinished, for example when the request
/// future is cancelled, ends the registration without caching anything.
pub(crate) struct Registration<'a> {
    coherence: &'a Coherence,
    l1: &'a L1,
    key: Arc<[u8]>,
    generation: u64,
    open: bool,
}

impl<'a> Registration<'a> {
    pub(crate) fn begin(coherence: &'a Coherence, l1: &'a L1, key: &Arc<[u8]>) -> Self {
        let generation = coherence.begin(key);
        Self {
            coherence,
            l1,
            key: key.clone(),
            generation,
            open: true,
        }
    }

    /// Ends the registration, caching `value` if nothing newer was seen meanwhile.
    pub(crate) fn finish(mut self, value: Option<(&Versioned, Option<Duration>)>) -> bool {
        self.open = false;
        self.coherence
            .finish(self.l1, &self.key, self.generation, value)
    }

    /// Ends the registration of a refresh, replacing the stale copy at version
    /// `stale` with `value`, unless an invalidation or reset arrived meanwhile or
    /// the copy has changed.
    pub(crate) fn finish_replacing(
        mut self,
        value: &Versioned,
        ttl: Option<Duration>,
        stale: u64,
    ) -> bool {
        self.open = false;
        self.coherence.settle(
            self.l1,
            &self.key,
            self.generation,
            Some((value, ttl)),
            Some(stale),
        )
    }
}

impl Drop for Registration<'_> {
    fn drop(&mut self) {
        if self.open {
            self.coherence
                .finish(self.l1, &self.key, self.generation, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l1() -> L1 {
        Cache::builder(1 << 20).build()
    }

    fn value(version: u64) -> Versioned {
        Versioned {
            value: Arc::from(&b"v"[..]),
            version,
        }
    }

    fn key() -> Arc<[u8]> {
        Arc::from(&b"k"[..])
    }

    #[test]
    fn fetch_older_than_an_invalidation_is_not_cached() {
        let (coherence, l1, key) = (Coherence::default(), l1(), key());
        let generation = coherence.begin(&key);
        coherence.invalidate(&l1, &key, 8);
        assert!(!coherence.finish(&l1, &key, generation, Some((&value(7), None))));
        assert_eq!(l1.get(&key[..]), None);
        let generation = coherence.begin(&key);
        assert!(coherence.finish(&l1, &key, generation, Some((&value(9), None))));
        assert_eq!(l1.get(&key[..]).map(|v| v.version), Some(9));
    }

    #[test]
    fn invalidation_keeps_newer_copies() {
        let (coherence, l1, key) = (Coherence::default(), l1(), key());
        let generation = coherence.begin(&key);
        coherence.finish(&l1, &key, generation, Some((&value(5), None)));
        coherence.invalidate(&l1, &key, 5);
        assert!(
            l1.get(&key[..]).is_some(),
            "own write at the same version stays"
        );
        coherence.invalidate(&l1, &key, 6);
        assert!(l1.get(&key[..]).is_none());
    }

    #[test]
    fn older_result_does_not_replace_a_newer_copy() {
        let (coherence, l1, key) = (Coherence::default(), l1(), key());
        let slow = coherence.begin(&key);
        let fast = coherence.begin(&key);
        assert!(coherence.finish(&l1, &key, fast, Some((&value(9), None))));
        assert!(!coherence.finish(&l1, &key, slow, Some((&value(4), None))));
        assert_eq!(l1.get(&key[..]).map(|v| v.version), Some(9));
    }

    #[test]
    fn dropped_registration_is_ended() {
        let (coherence, l1, key) = (Coherence::default(), l1(), key());
        let registration = Registration::begin(&coherence, &l1, &key);
        assert_eq!(coherence.lock().fetching.len(), 1);
        drop(registration);
        assert!(coherence.lock().fetching.is_empty());
        let registration = Registration::begin(&coherence, &l1, &key);
        assert!(registration.finish(Some((&value(2), None))));
        assert!(coherence.lock().fetching.is_empty());
    }

    #[test]
    fn reset_discards_fetches_in_flight() {
        let (coherence, l1, key) = (Coherence::default(), l1(), key());
        let generation = coherence.begin(&key);
        coherence.reset(&l1);
        assert!(!coherence.finish(&l1, &key, generation, Some((&value(3), None))));
        assert_eq!(l1.entry_count(), 0);
    }

    #[test]
    fn local_values_need_a_quiet_fetch_and_any_invalidation_removes_them() {
        let (coherence, l1, key) = (Coherence::default(), l1(), key());
        let generation = coherence.begin(&key);
        assert!(coherence.finish(&l1, &key, generation, Some((&value(0), None))));
        coherence.invalidate(&l1, &key, 1);
        assert_eq!(l1.get(&key[..]), None);
        let generation = coherence.begin(&key);
        coherence.invalidate(&l1, &key, 1);
        assert!(!coherence.finish(&l1, &key, generation, Some((&value(0), None))));
    }
}
