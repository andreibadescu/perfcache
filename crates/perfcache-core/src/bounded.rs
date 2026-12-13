//! A hash table and its eviction policy sharing one memory budget, used by the L1
//! cache's shards and the L2 server's store.
//!
//! The budget bounds the entries' weights plus what the table and the policy really
//! allocate. A table grows only when its live entries need it and the budget can
//! pay for it; otherwise it is rebuilt at its size, which clears removed entries,
//! and the policy evicts until the entries fit.

use hashbrown::HashTable;

use crate::policy::{Evicted, NodeId};
use crate::{FrequencySketch, Policy};

/// An entry stored in a [`Bounded`] table: its key's hash and its policy node.
pub trait Stored {
    /// The hash the table and policy file the entry under.
    fn hash(&self) -> u64;
    /// The entry's node in the policy.
    fn node(&self) -> NodeId;
}

/// Bytes a table and policy allocate, whatever they hold.
#[must_use]
pub fn structure<E>(table: &HashTable<E>, policy: &Policy) -> u64 {
    (table.allocation_size() + policy.allocation_size()) as u64
}

/// A table, its policy and the budget they share, borrowed together.
///
/// `slots` is how many entries the table holds before it must grow, not counting
/// removed ones; the owner keeps it with the table and starts it at 0.
#[derive(Debug)]
pub struct Bounded<'a, E> {
    /// The entries.
    pub table: &'a mut HashTable<E>,
    /// The eviction policy for the entries.
    pub policy: &'a mut Policy,
    /// Bytes for the entries' weights, the table and the policy together.
    pub budget: u64,
    /// The table's capacity without removed entries.
    pub slots: &'a mut usize,
}

impl<E: Stored> Bounded<'_, E> {
    /// Moves evicted entries out of the table into `removed`, so the caller can
    /// drop them later, for example after releasing locks.
    pub fn take_evicted(&mut self, evicted: &[Evicted], removed: &mut Vec<E>) {
        for &Evicted { id, hash } in evicted {
            if let Ok(occupied) = self.table.find_entry(hash, |e| e.node() == id) {
                removed.push(occupied.remove().0);
            }
        }
    }

    /// Sets the policy's capacity for the current structures and entries and evicts
    /// until the entries fit. Call it after anything that can grow the table or the
    /// policy.
    pub fn fit(&mut self, evicted: &mut Vec<Evicted>, removed: &mut Vec<E>) {
        let start = evicted.len();
        self.policy.set_capacity(self.entry_capacity(), evicted);
        self.take_evicted(&evicted[start..], removed);
    }

    /// Makes sure the table can take one more entry. Returns `false` if the budget
    /// cannot pay even for a first table, in which case nothing is allocated.
    ///
    /// hashbrown doubles a table whose free slots are used up unless at most half
    /// of it is live, and removed entries use up free slots. While the live entries
    /// plus an eighth still fit, the table is rebuilt at its size instead. A larger
    /// table, with the policy reserved to match, must fit the budget with the
    /// entries; if not, the policy's next victims are evicted until the live entries
    /// fit the current size.
    pub fn reserve_one(&mut self, evicted: &mut Vec<Evicted>, removed: &mut Vec<E>) -> bool {
        if self.table.len() < self.table.capacity() {
            return true;
        }
        let needed = |live: usize| live + live / 8 + 1;
        if needed(self.table.len()) > *self.slots && self.grow_affordable() {
            let fresh = HashTable::with_capacity(needed(self.table.len()));
            let grown = fresh.capacity();
            self.rebuild(fresh);
            self.policy.reserve(grown + 1);
            *self.slots = grown;
            return true;
        }
        if *self.slots == 0 {
            return false;
        }
        while !self.table.is_empty() && needed(self.table.len()) > *self.slots {
            let start = evicted.len();
            self.policy.evict_one(evicted);
            self.take_evicted(&evicted[start..], removed);
        }
        self.rebuild(HashTable::with_capacity(*self.slots));
        true
    }

    /// The policy's capacity: what the structures leave of the budget, but no more
    /// than the entries could ever use once the structures have grown for them.
    /// Without that cap a filling table would size the window and protected
    /// segments for room the structures will take back, and keys read only while it
    /// fills would stay in an oversized window.
    fn entry_capacity(&self) -> u64 {
        // A full table has 8/7 slots per entry, each with a control byte.
        let least = ((size_of::<E>() + 1) * 8 / 7
            + Policy::NODE_BYTES
            + size_of::<NodeId>()
            + FrequencySketch::BYTES_PER_ENTRY) as u64;
        let left = self
            .budget
            .saturating_sub(structure(self.table, self.policy));
        let Some(average) = self.policy.weight().checked_div(self.policy.len() as u64) else {
            return left;
        };
        let most = u128::from(self.budget) * u128::from(average) / u128::from(average + least);
        left.min(u64::try_from(most).unwrap_or(u64::MAX))
    }

    /// Whether the budget can pay for the table to grow, checked before allocating.
    ///
    /// The live entries plus an eighth need at most 9/7 of the current slots, so the
    /// buckets double and the new table allocates at most twice the current one, or
    /// a first table of at most 8 buckets. The policy is reserved for the doubled
    /// slots.
    fn grow_affordable(&self) -> bool {
        let current = self.table.allocation_size() as u64;
        // A first table has at most 8 buckets, each with a control byte, plus a group.
        let first = (8 * (size_of::<E>() + 1) + 16) as u64;
        let table = if current == 0 { first } else { 2 * current };
        let slots = (2 * *self.slots).max(*self.slots + 8);
        let after = table + self.policy.allocation_for(slots + 1) as u64;
        self.policy.weight() + after <= self.budget
    }

    fn rebuild(&mut self, mut fresh: HashTable<E>) {
        for entry in self.table.drain() {
            fresh.insert_unique(entry.hash(), entry, Stored::hash);
        }
        *self.table = fresh;
    }
}
