//! W-TinyLFU eviction over weighted entries.
//!
//! New entries enter a small LRU window. An entry pushed out of the window becomes
//! a candidate for the main area, a segmented LRU with a probation and a protected
//! segment. The candidate is admitted only if the [`FrequencySketch`] rates it more
//! popular than the main area's least recently used entry, so a burst of keys read
//! once cannot push out keys that are read often.
//!
//! The policy tracks entries by [`NodeId`] and key hash only. The owner keeps the
//! keys and values, and removes the entries the policy reports as evicted.

use crate::sketch::FrequencySketch;

/// Identifies an entry tracked by a [`Policy`]. Ids are reused after removal.
pub type NodeId = u32;

const NIL: NodeId = NodeId::MAX;
/// Share of the capacity given to the window, in percent.
const WINDOW_PERCENT: u64 = 1;
/// Share of the main area given to the protected segment, in percent.
const PROTECTED_PERCENT: u64 = 80;
/// Entries the sketch is sized for when the policy starts.
const INITIAL_SKETCH_ENTRIES: usize = 64;

/// The part of the policy an entry is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Segment {
    /// The LRU window that every new entry enters.
    Window = 0,
    /// Main-area entries that have not been read since they were admitted or demoted.
    Probation = 1,
    /// Main-area entries read at least once since admission.
    Protected = 2,
}

/// An entry the policy removed to stay within capacity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Evicted {
    /// The id the entry had. It may be reused by the next insert.
    pub id: NodeId,
    /// The key hash given when the entry was inserted.
    pub hash: u64,
}

#[derive(Debug, Clone)]
struct Node {
    hash: u64,
    weight: u64,
    prev: NodeId,
    next: NodeId,
    segment: Segment,
    live: bool,
}

/// A doubly linked list from least (head) to most (tail) recently used.
#[derive(Debug, Clone, Copy)]
struct List {
    head: NodeId,
    tail: NodeId,
    weight: u64,
    len: usize,
}

impl List {
    const EMPTY: Self = Self {
        head: NIL,
        tail: NIL,
        weight: 0,
        len: 0,
    };
}

/// W-TinyLFU admission and eviction for entries with weights.
///
/// The total weight never exceeds the capacity after a call returns. An entry
/// heavier than the whole capacity is refused.
#[derive(Debug, Clone)]
pub struct Policy {
    sketch: FrequencySketch,
    nodes: Vec<Node>,
    free: Vec<NodeId>,
    lists: [List; 3],
    capacity: u64,
    window_capacity: u64,
    protected_capacity: u64,
}

impl Policy {
    /// Bytes of bookkeeping per entry slot, not counting spare capacity.
    pub const NODE_BYTES: usize = size_of::<Node>();

    /// Creates a policy that holds at most `capacity` units of weight.
    #[must_use]
    pub fn new(capacity: u64) -> Self {
        let window_capacity = percent(capacity, WINDOW_PERCENT);
        Self {
            // A small policy starts with a small sketch, so a tiny owner's budget can
            // hold it: one entry per KiB of capacity, up to the usual start.
            sketch: FrequencySketch::new(
                usize::try_from(capacity / 1024)
                    .unwrap_or(usize::MAX)
                    .clamp(1, INITIAL_SKETCH_ENTRIES),
            ),
            nodes: Vec::new(),
            free: Vec::new(),
            lists: [List::EMPTY; 3],
            capacity,
            window_capacity,
            protected_capacity: percent(capacity - window_capacity, PROTECTED_PERCENT),
        }
    }

    /// Returns the maximum total weight.
    #[must_use]
    pub fn capacity(&self) -> u64 {
        self.capacity
    }

    /// Returns the total weight of the entries held.
    #[must_use]
    pub fn weight(&self) -> u64 {
        self.lists.iter().map(|list| list.weight).sum()
    }

    /// Returns the number of entries held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lists.iter().map(|list| list.len).sum()
    }

    /// Returns whether the policy holds no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Returns the bytes allocated for entry bookkeeping and the frequency sketch.
    ///
    /// Each part at most doubles past what its entries need, so per entry this stays
    /// below `2 * (NODE_BYTES + size_of::<NodeId>() + FrequencySketch::BYTES_PER_ENTRY)`
    /// plus the sketch's initial size.
    #[must_use]
    pub fn allocation_size(&self) -> usize {
        self.nodes.capacity() * Self::NODE_BYTES
            + self.free.capacity() * size_of::<NodeId>()
            + self.sketch.allocation_size()
    }

    /// Returns the total weight of one segment.
    #[must_use]
    pub fn segment_weight(&self, segment: Segment) -> u64 {
        self.lists[segment as usize].weight
    }

    /// Returns the key hash of a live entry, or `None` if the id is free.
    #[must_use]
    pub fn hash_of(&self, id: NodeId) -> Option<u64> {
        self.live(id).map(|node| node.hash)
    }

    /// Returns the segment of a live entry, or `None` if the id is free.
    #[must_use]
    pub fn segment_of(&self, id: NodeId) -> Option<Segment> {
        self.live(id).map(|node| node.segment)
    }

    /// Returns the hashes in one segment, from least to most recently used.
    pub fn hashes(&self, segment: Segment) -> impl Iterator<Item = u64> + '_ {
        let mut id = self.lists[segment as usize].head;
        std::iter::from_fn(move || {
            let node = self.nodes.get(id as usize)?;
            id = node.next;
            Some(node.hash)
        })
    }

    /// Records an access to a key without changing the entries held, for example
    /// a miss that will not be followed by an insert.
    pub fn record_miss(&mut self, hash: u64) {
        self.sketch.increment(hash);
    }

    /// Adds an entry and evicts entries until the total weight fits.
    ///
    /// Returns the new entry's id, or `None` if it was not admitted, either because
    /// it is heavier than the capacity or because it lost admission at once. Evicted
    /// entries are appended to `evicted` and never include the new entry.
    pub fn insert(&mut self, hash: u64, weight: u64, evicted: &mut Vec<Evicted>) -> Option<NodeId> {
        self.sketch.increment(hash);
        if weight > self.capacity {
            return None;
        }
        let id = self.allocate(hash, weight);
        self.push_back(Segment::Window, id);
        self.sketch.ensure_capacity(self.len());
        self.evict(evicted);
        Self::take_back(id, evicted)
    }

    /// Records a read of a live entry and moves it towards the protected segment.
    ///
    /// Returns `false` and does nothing if the id is free.
    pub fn access(&mut self, id: NodeId) -> bool {
        let Some(node) = self.live(id) else {
            return false;
        };
        let (hash, segment) = (node.hash, node.segment);
        self.sketch.increment(hash);
        self.unlink(id);
        match segment {
            Segment::Window => self.push_back(Segment::Window, id),
            Segment::Probation | Segment::Protected => {
                self.push_back(Segment::Protected, id);
                self.demote_protected_overflow();
            }
        }
        true
    }

    /// Changes the weight of a live entry, counts it as an access and evicts
    /// entries until the total weight fits.
    ///
    /// Returns `false` if the entry is no longer held afterwards, because the id was
    /// free, the new weight exceeds the capacity or the entry itself was evicted.
    /// Other evicted entries are appended to `evicted`.
    pub fn update(&mut self, id: NodeId, weight: u64, evicted: &mut Vec<Evicted>) -> bool {
        let Some(node) = self.live(id) else {
            return false;
        };
        if weight > self.capacity {
            self.remove(id);
            return false;
        }
        let old = node.weight;
        let list = &mut self.lists[node.segment as usize];
        list.weight = list.weight - old + weight;
        self.nodes[id as usize].weight = weight;
        self.access(id);
        self.evict(evicted);
        Self::take_back(id, evicted).is_some()
    }

    /// Allocates bookkeeping for `entries` entries at once, so inserts up to that
    /// many allocate nothing. An owner that bounds its total memory reserves when it
    /// grows its own table, and checks the cost first with [`Policy::allocation_for`].
    pub fn reserve(&mut self, entries: usize) {
        self.nodes
            .reserve_exact(entries.saturating_sub(self.nodes.len()));
        self.free
            .reserve_exact(entries.saturating_sub(self.free.len()));
        self.sketch.ensure_capacity(entries);
    }

    /// Returns what [`Policy::allocation_size`] would be after `reserve(entries)`.
    #[must_use]
    pub fn allocation_for(&self, entries: usize) -> usize {
        entries.max(self.nodes.capacity()) * Self::NODE_BYTES
            + entries.max(self.free.capacity()) * size_of::<NodeId>()
            + self.sketch.allocation_for(entries)
    }

    /// Evicts one entry to make room by count rather than weight, deciding as
    /// admission does: the oldest window entry moves to probation and the less
    /// frequent of it and the main area's victim is evicted. With an empty window,
    /// the main area's least recently used entry goes. Does nothing when empty.
    pub fn evict_one(&mut self, evicted: &mut Vec<Evicted>) {
        let candidate = self.lists[Segment::Window as usize].head;
        if candidate == NIL {
            let victim = [Segment::Probation, Segment::Protected]
                .into_iter()
                .map(|segment| self.lists[segment as usize].head)
                .find(|&head| head != NIL);
            if let Some(victim) = victim {
                self.evict_node(victim, evicted);
            }
            return;
        }
        self.unlink(candidate);
        self.push_back(Segment::Probation, candidate);
        let probation = self.lists[Segment::Probation as usize].head;
        let victim = if probation == candidate {
            self.lists[Segment::Protected as usize].head
        } else {
            probation
        };
        let loses = victim == NIL
            || self.sketch.frequency(self.nodes[candidate as usize].hash)
                <= self.sketch.frequency(self.nodes[victim as usize].hash);
        self.evict_node(if loses { candidate } else { victim }, evicted);
    }

    /// Changes the maximum total weight and evicts entries until the total fits,
    /// for an owner whose own allocations take a varying share of a fixed budget.
    /// Evicted entries are appended to `evicted`.
    pub fn set_capacity(&mut self, capacity: u64, evicted: &mut Vec<Evicted>) {
        if capacity == self.capacity {
            return;
        }
        self.capacity = capacity;
        self.window_capacity = percent(capacity, WINDOW_PERCENT);
        self.protected_capacity = percent(capacity - self.window_capacity, PROTECTED_PERCENT);
        self.demote_protected_overflow();
        self.evict(evicted);
    }

    /// Removes a live entry. Returns `false` if the id was free.
    pub fn remove(&mut self, id: NodeId) -> bool {
        if self.live(id).is_none() {
            return false;
        }
        self.unlink(id);
        self.release(id);
        true
    }

    /// Removes every entry. Frequencies are kept.
    pub fn clear(&mut self) {
        self.nodes.clear();
        self.free.clear();
        self.lists = [List::EMPTY; 3];
    }

    fn live(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id as usize).filter(|node| node.live)
    }

    /// Removes `id` from `evicted` if it is there, returning `None` in that case.
    fn take_back(id: NodeId, evicted: &mut Vec<Evicted>) -> Option<NodeId> {
        match evicted.iter().position(|e| e.id == id) {
            Some(index) => {
                evicted.swap_remove(index);
                None
            }
            None => Some(id),
        }
    }

    fn evict(&mut self, evicted: &mut Vec<Evicted>) {
        while self.lists[Segment::Window as usize].weight > self.window_capacity {
            let candidate = self.lists[Segment::Window as usize].head;
            self.unlink(candidate);
            self.push_back(Segment::Probation, candidate);
            self.admit(candidate, evicted);
        }
        // Removals and weight changes can leave the main area over its share.
        while self.weight() > self.capacity {
            let victim = [Segment::Probation, Segment::Protected, Segment::Window]
                .into_iter()
                .map(|segment| self.lists[segment as usize].head)
                .find(|&head| head != NIL)
                .unwrap_or(NIL);
            self.evict_node(victim, evicted);
        }
    }

    /// Makes room for a candidate that just entered probation, or evicts it if it
    /// is not more frequent than the main area's least recently used entry.
    fn admit(&mut self, candidate: NodeId, evicted: &mut Vec<Evicted>) {
        while self.weight() > self.capacity {
            let probation = self.lists[Segment::Probation as usize].head;
            let victim = if probation == candidate {
                self.lists[Segment::Protected as usize].head
            } else {
                probation
            };
            if victim == NIL {
                self.evict_node(candidate, evicted);
                return;
            }
            let candidate_frequency = self.sketch.frequency(self.nodes[candidate as usize].hash);
            let victim_frequency = self.sketch.frequency(self.nodes[victim as usize].hash);
            if candidate_frequency > victim_frequency {
                self.evict_node(victim, evicted);
            } else {
                self.evict_node(candidate, evicted);
                return;
            }
        }
    }

    fn demote_protected_overflow(&mut self) {
        while self.lists[Segment::Protected as usize].weight > self.protected_capacity {
            let head = self.lists[Segment::Protected as usize].head;
            self.unlink(head);
            self.push_back(Segment::Probation, head);
        }
    }

    fn evict_node(&mut self, id: NodeId, evicted: &mut Vec<Evicted>) {
        evicted.push(Evicted {
            id,
            hash: self.nodes[id as usize].hash,
        });
        self.unlink(id);
        self.release(id);
    }

    fn allocate(&mut self, hash: u64, weight: u64) -> NodeId {
        let node = Node {
            hash,
            weight,
            prev: NIL,
            next: NIL,
            segment: Segment::Window,
            live: true,
        };
        if let Some(id) = self.free.pop() {
            self.nodes[id as usize] = node;
            return id;
        }
        let id = NodeId::try_from(self.nodes.len())
            .ok()
            .filter(|&id| id != NIL)
            .expect("a policy holds fewer than 2^32 - 1 entries");
        self.nodes.push(node);
        id
    }

    fn release(&mut self, id: NodeId) {
        self.nodes[id as usize].live = false;
        self.free.push(id);
    }

    fn push_back(&mut self, segment: Segment, id: NodeId) {
        let list = &mut self.lists[segment as usize];
        let tail = list.tail;
        list.tail = id;
        if tail == NIL {
            list.head = id;
        }
        list.len += 1;
        let node = &mut self.nodes[id as usize];
        list.weight += node.weight;
        node.segment = segment;
        node.prev = tail;
        node.next = NIL;
        if tail != NIL {
            self.nodes[tail as usize].next = id;
        }
    }

    fn unlink(&mut self, id: NodeId) {
        let Node {
            prev,
            next,
            segment,
            weight,
            ..
        } = self.nodes[id as usize];
        let list = &mut self.lists[segment as usize];
        list.len -= 1;
        list.weight -= weight;
        if prev == NIL {
            list.head = next;
        } else {
            self.nodes[prev as usize].next = next;
        }
        if next == NIL {
            list.tail = prev;
        } else {
            self.nodes[next as usize].prev = prev;
        }
        let node = &mut self.nodes[id as usize];
        node.prev = NIL;
        node.next = NIL;
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "for percent <= 100 the result is at most value, a u64"
)]
fn percent(value: u64, percent: u64) -> u64 {
    (u128::from(value) * u128::from(percent) / 100) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn insert(policy: &mut Policy, hash: u64, weight: u64) -> (Option<NodeId>, Vec<Evicted>) {
        let mut evicted = Vec::new();
        let id = policy.insert(hash, weight, &mut evicted);
        (id, evicted)
    }

    #[test]
    fn splits_capacity_into_window_and_segments() {
        let policy = Policy::new(10_000);
        assert_eq!(policy.window_capacity, 100);
        assert_eq!(policy.protected_capacity, 7_920);
    }

    #[test]
    fn largest_capacity_does_not_overflow() {
        let mut policy = Policy::new(u64::MAX);
        assert_eq!(policy.window_capacity, u64::MAX / 100);
        assert!(insert(&mut policy, 1, u64::MAX / 2).0.is_some());
    }

    #[test]
    fn refuses_entries_heavier_than_capacity() {
        let mut policy = Policy::new(100);
        assert_eq!(insert(&mut policy, 1, 101), (None, vec![]));
        assert!(policy.is_empty());
        assert!(insert(&mut policy, 2, 100).0.is_some());
    }

    #[test]
    fn fills_without_evicting_until_full() {
        let mut policy = Policy::new(1_000);
        for hash in 0..10 {
            let (id, evicted) = insert(&mut policy, hash, 100);
            assert!(id.is_some());
            assert_eq!(evicted.len(), 0);
        }
        assert_eq!(policy.weight(), 1_000);
        assert_eq!(policy.len(), 10);
    }

    #[test]
    fn read_moves_probation_entry_to_protected() {
        let mut policy = Policy::new(1_000);
        let (id, _) = insert(&mut policy, 1, 100);
        let id = id.unwrap();
        assert_eq!(policy.segment_of(id), Some(Segment::Probation));
        assert!(policy.access(id));
        assert_eq!(policy.segment_of(id), Some(Segment::Protected));
    }

    #[test]
    fn protected_overflow_is_demoted_to_probation() {
        let mut policy = Policy::new(1_000);
        let ids: Vec<NodeId> = (0..9)
            .map(|h| insert(&mut policy, h, 100).0.unwrap())
            .collect();
        for &id in &ids {
            policy.access(id);
        }
        assert!(policy.segment_weight(Segment::Protected) <= policy.protected_capacity);
        assert_eq!(policy.segment_of(ids[0]), Some(Segment::Probation));
        assert_eq!(policy.segment_of(ids[8]), Some(Segment::Protected));
    }

    #[test]
    fn frequent_candidate_replaces_rare_victim() {
        let mut policy = Policy::new(1_000);
        for hash in 0..10 {
            insert(&mut policy, hash, 100);
        }
        for _ in 0..5 {
            policy.record_miss(99);
        }
        let (id, evicted) = insert(&mut policy, 99, 100);
        assert!(id.is_some());
        assert_eq!(evicted.len(), 1);
        assert_eq!(evicted[0].hash, 0);
    }

    #[test]
    fn rare_candidate_is_refused() {
        let mut policy = Policy::new(1_000);
        for hash in 0..10 {
            insert(&mut policy, hash, 100);
        }
        let (id, evicted) = insert(&mut policy, 99, 100);
        assert_eq!(id, None);
        assert_eq!(evicted.len(), 0);
        assert_eq!(policy.weight(), 1_000);
    }

    #[test]
    fn heavier_update_evicts_others() {
        let mut policy = Policy::new(1_000);
        let ids: Vec<NodeId> = (0..10)
            .map(|h| insert(&mut policy, h, 100).0.unwrap())
            .collect();
        let mut evicted = Vec::new();
        assert!(policy.update(ids[9], 300, &mut evicted));
        assert_eq!(evicted.len(), 2);
        assert_eq!(policy.weight(), 1_000);
        assert!(!policy.update(ids[9], 1_001, &mut evicted));
        assert_eq!(policy.hash_of(ids[9]), None);
    }

    #[test]
    fn removed_ids_are_reused_and_stale_ids_ignored() {
        let mut policy = Policy::new(1_000);
        let a = insert(&mut policy, 1, 100).0.unwrap();
        assert!(policy.remove(a));
        assert!(!policy.remove(a));
        assert!(!policy.access(a));
        let b = insert(&mut policy, 2, 100).0.unwrap();
        assert_eq!(a, b);
        assert_eq!(policy.hash_of(b), Some(2));
    }

    #[test]
    fn hot_entries_survive_a_scan() {
        let mut policy = Policy::new(2_000);
        let hot: Vec<NodeId> = (0..1_000)
            .map(|h| insert(&mut policy, h, 1).0.unwrap())
            .collect();
        for _ in 0..99 {
            for &id in &hot {
                policy.access(id);
            }
        }
        let mut evicted = Vec::new();
        for hash in 1_000..1_001_000 {
            policy.insert(hash, 1, &mut evicted);
        }
        let kept = hot
            .iter()
            .zip(0..)
            .filter(|&(&id, h)| policy.hash_of(id) == Some(h))
            .count();
        assert!(kept >= 950, "kept {kept} of 1000 hot entries");
        assert!(policy.weight() <= 2_000);
    }

    #[test]
    fn clear_empties_the_policy() {
        let mut policy = Policy::new(1_000);
        for hash in 0..5 {
            insert(&mut policy, hash, 100);
        }
        policy.clear();
        assert!(policy.is_empty());
        assert_eq!(policy.weight(), 0);
        assert!(insert(&mut policy, 9, 100).0.is_some());
    }

    #[test]
    fn lowering_the_capacity_evicts_until_it_fits() {
        let mut policy = Policy::new(1_000);
        for hash in 0..10u64 {
            insert(&mut policy, hash, 100);
        }
        let mut evicted = Vec::new();
        policy.set_capacity(500, &mut evicted);
        assert!(policy.weight() <= 500, "weight {}", policy.weight());
        assert_eq!(policy.capacity(), 500);
        assert_eq!(policy.len() + evicted.len(), 10);
        let mut more = Vec::new();
        policy.set_capacity(2_000, &mut more);
        assert!(more.is_empty(), "raising the capacity evicts nothing");
        assert_eq!(policy.weight() + 100 * evicted.len() as u64, 1_000);
    }

    #[test]
    fn reserved_entries_allocate_nothing_more() {
        let mut policy = Policy::new(u64::MAX);
        policy.reserve(1_000);
        let reserved = policy.allocation_size();
        assert_eq!(policy.allocation_for(1_000), reserved);
        assert!(policy.allocation_for(2_000) > reserved);
        for hash in 0..1_000u64 {
            insert(&mut policy, hash, 1);
        }
        assert_eq!(policy.len(), 1_000);
        assert_eq!(policy.allocation_size(), reserved);
    }

    #[test]
    fn evicting_by_count_keeps_frequent_entries() {
        let mut policy = Policy::new(10_000);
        for hash in 0..20u64 {
            insert(&mut policy, hash, 100);
        }
        // Read the first ten often, so they sit in the protected segment.
        for _ in 0..10 {
            for hash in 0..10u64 {
                policy.record_miss(hash);
            }
        }
        for _ in 0..10 {
            insert(&mut policy, 1_000, 100);
            let mut evicted = Vec::new();
            policy.evict_one(&mut evicted);
            assert_eq!(evicted.len(), 1);
            assert!(
                evicted[0].hash >= 10,
                "evicted frequent key {}",
                evicted[0].hash
            );
        }
    }
}
