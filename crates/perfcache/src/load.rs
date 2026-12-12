//! One load per key: the in-flight table behind `get_or_load`.

use std::borrow::Borrow;
use std::sync::{Mutex, MutexGuard, PoisonError};

use hashbrown::HashTable;
use tokio::sync::watch;

use crate::error::LoadError;

/// A finished load's result. `None` until the leader finishes.
pub(crate) type Outcome<V> = Option<Result<V, LoadError>>;

#[derive(Debug)]
struct InFlight<K, V> {
    key: K,
    hash: u64,
    id: u64,
    result: watch::Receiver<Outcome<V>>,
}

/// The loads running in one shard, keyed like the shard's entries.
#[derive(Debug)]
pub(crate) struct Loads<K, V> {
    table: Mutex<HashTable<InFlight<K, V>>>,
}

/// What a caller should do about a key that is not cached.
pub(crate) enum Claim<V> {
    /// Another caller is loading the key. Wait for its result.
    Wait(watch::Receiver<Outcome<V>>),
    /// This caller now owns the load and must finish it or drop the sender.
    Lead {
        id: u64,
        sender: watch::Sender<Outcome<V>>,
    },
}

impl<K, V> Loads<K, V> {
    pub(crate) fn new() -> Self {
        Self {
            table: Mutex::new(HashTable::new()),
        }
    }

    /// Joins the key's load, or registers a new one with `id` if there is none.
    ///
    /// `check` runs with the table locked when no load is running, so a load that
    /// finished just before can be noticed: if it returns a value, that is returned
    /// instead of a claim.
    pub(crate) fn claim<Q>(
        &self,
        hash: u64,
        key: &Q,
        id: u64,
        check: impl FnOnce() -> Option<V>,
        owned: impl FnOnce() -> K,
    ) -> Result<Claim<V>, V>
    where
        K: Borrow<Q>,
        Q: Eq + ?Sized,
    {
        let mut table = self.lock();
        if let Some(load) = table.find(hash, |l| l.key.borrow() == key) {
            return Ok(Claim::Wait(load.result.clone()));
        }
        if let Some(value) = check() {
            return Err(value);
        }
        let (sender, result) = watch::channel(None);
        table.insert_unique(
            hash,
            InFlight {
                key: owned(),
                hash,
                id,
                result,
            },
            |l| l.hash,
        );
        Ok(Claim::Lead { id, sender })
    }

    /// Registers a new load with `id` unless one is already running.
    pub(crate) fn start(&self, hash: u64, key: &K, id: u64) -> Option<watch::Sender<Outcome<V>>>
    where
        K: Eq + Clone,
    {
        match self.claim(hash, key, id, || None, || key.clone()) {
            Ok(Claim::Lead { sender, .. }) => Some(sender),
            Ok(Claim::Wait(_)) | Err(_) => None,
        }
    }

    /// Removes the load registered with `id`. Later callers start a new load.
    pub(crate) fn release(&self, hash: u64, id: u64) {
        let removed = self
            .lock()
            .find_entry(hash, |l| l.id == id)
            .ok()
            .map(|e| e.remove().0);
        drop(removed);
    }

    fn lock(&self) -> MutexGuard<'_, HashTable<InFlight<K, V>>> {
        self.table.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Waits for another caller's load. Returns `None` if that caller gave up without
/// a result, for example because its task was cancelled, so the waiter can retry.
pub(crate) async fn wait<V: Clone>(
    mut result: watch::Receiver<Outcome<V>>,
) -> Option<Result<V, LoadError>> {
    let outcome = result.wait_for(Option::is_some).await.ok()?;
    outcome.clone()
}
