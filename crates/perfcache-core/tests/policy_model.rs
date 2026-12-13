//! Property tests: the linked-list policy matches a simple reference model.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers fail the test on any setup error"
)]

use std::collections::{HashMap, HashSet, VecDeque};

use perfcache_core::FrequencySketch;
use perfcache_core::policy::{Evicted, NodeId, Policy, Segment};
use proptest::prelude::*;

const SEGMENTS: [Segment; 3] = [Segment::Window, Segment::Probation, Segment::Protected];

/// The same W-TinyLFU rules over three deques of `(key, weight)`, with linear scans.
struct Model {
    sketch: FrequencySketch,
    segments: [VecDeque<(u64, u64)>; 3],
    capacity: u64,
    window_capacity: u64,
    protected_capacity: u64,
}

impl Model {
    fn new(capacity: u64) -> Self {
        let window_capacity = capacity / 100;
        Self {
            // The policy starts with one sketch entry per KiB of capacity, up to 64.
            sketch: FrequencySketch::new(
                usize::try_from(capacity / 1024).unwrap_or(64).clamp(1, 64),
            ),
            segments: Default::default(),
            capacity,
            window_capacity,
            protected_capacity: (capacity - window_capacity) * 80 / 100,
        }
    }

    fn weight_of(&self, segment: Segment) -> u64 {
        self.segments[segment as usize]
            .iter()
            .map(|&(_, w)| w)
            .sum()
    }

    fn total(&self) -> u64 {
        SEGMENTS.iter().map(|&s| self.weight_of(s)).sum()
    }

    fn len(&self) -> usize {
        self.segments.iter().map(VecDeque::len).sum()
    }

    fn find(&self, key: u64) -> Option<(Segment, usize)> {
        SEGMENTS.iter().find_map(|&s| {
            let index = self.segments[s as usize]
                .iter()
                .position(|&(k, _)| k == key)?;
            Some((s, index))
        })
    }

    fn take(&mut self, key: u64) -> Option<(Segment, (u64, u64))> {
        let (segment, index) = self.find(key)?;
        Some((segment, self.segments[segment as usize].remove(index)?))
    }

    fn insert(&mut self, key: u64, weight: u64, evicted: &mut Vec<u64>) -> bool {
        self.sketch.increment(key);
        if weight > self.capacity {
            return false;
        }
        self.segments[Segment::Window as usize].push_back((key, weight));
        self.sketch.ensure_capacity(self.len());
        self.evict(evicted);
        take_back(key, evicted)
    }

    fn access(&mut self, key: u64) {
        let Some((segment, entry)) = self.take(key) else {
            return;
        };
        self.sketch.increment(key);
        if segment == Segment::Window {
            self.segments[Segment::Window as usize].push_back(entry);
            return;
        }
        self.segments[Segment::Protected as usize].push_back(entry);
        while self.weight_of(Segment::Protected) > self.protected_capacity {
            let head = self.segments[Segment::Protected as usize]
                .pop_front()
                .unwrap();
            self.segments[Segment::Probation as usize].push_back(head);
        }
    }

    fn update(&mut self, key: u64, weight: u64, evicted: &mut Vec<u64>) -> bool {
        let Some((segment, index)) = self.find(key) else {
            return false;
        };
        if weight > self.capacity {
            self.take(key);
            return false;
        }
        self.segments[segment as usize][index].1 = weight;
        self.access(key);
        self.evict(evicted);
        take_back(key, evicted)
    }

    fn remove(&mut self, key: u64) -> bool {
        self.take(key).is_some()
    }

    fn evict(&mut self, evicted: &mut Vec<u64>) {
        while self.weight_of(Segment::Window) > self.window_capacity {
            let candidate = self.segments[Segment::Window as usize].pop_front().unwrap();
            self.segments[Segment::Probation as usize].push_back(candidate);
            self.admit(candidate.0, evicted);
        }
        while self.total() > self.capacity {
            let segment = [Segment::Probation, Segment::Protected, Segment::Window]
                .into_iter()
                .find(|&s| !self.segments[s as usize].is_empty())
                .unwrap();
            let (key, _) = self.segments[segment as usize].pop_front().unwrap();
            evicted.push(key);
        }
    }

    fn admit(&mut self, candidate: u64, evicted: &mut Vec<u64>) {
        while self.total() > self.capacity {
            let probation = self.segments[Segment::Probation as usize]
                .front()
                .map(|e| e.0);
            let victim = if probation == Some(candidate) {
                self.segments[Segment::Protected as usize]
                    .front()
                    .map(|e| e.0)
            } else {
                probation
            };
            let Some(victim) = victim else {
                self.take(candidate);
                evicted.push(candidate);
                return;
            };
            if self.sketch.frequency(candidate) > self.sketch.frequency(victim) {
                self.take(victim);
                evicted.push(victim);
            } else {
                self.take(candidate);
                evicted.push(candidate);
                return;
            }
        }
    }
}

fn take_back(key: u64, evicted: &mut Vec<u64>) -> bool {
    match evicted.iter().position(|&k| k == key) {
        Some(index) => {
            evicted.swap_remove(index);
            false
        }
        None => true,
    }
}

#[derive(Debug, Clone)]
enum Op {
    Put(u64, u64),
    Read(u64),
    Remove(u64),
    Miss(u64),
}

fn op() -> impl Strategy<Value = Op> {
    let key = 0..48u64;
    let weight = 1..=120u64;
    prop_oneof![
        4 => (key.clone(), weight).prop_map(|(k, w)| Op::Put(k, w)),
        4 => key.clone().prop_map(Op::Read),
        1 => key.clone().prop_map(Op::Remove),
        1 => key.prop_map(Op::Miss),
    ]
}

fn evicted_keys(evicted: &[Evicted], ids: &mut HashMap<u64, NodeId>) -> HashSet<u64> {
    evicted
        .iter()
        .map(|e| {
            assert_eq!(ids.remove(&e.hash), Some(e.id), "evicted entry was tracked");
            e.hash
        })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn policy_matches_reference_model(
        capacity in 1..=600u64,
        ops in prop::collection::vec(op(), 1..300),
    ) {
        let mut policy = Policy::new(capacity);
        let mut model = Model::new(capacity);
        let mut ids: HashMap<u64, NodeId> = HashMap::new();
        for op in ops {
            let mut evicted = Vec::new();
            let mut model_evicted = Vec::new();
            match op {
                Op::Put(key, weight) => {
                    if let Some(&id) = ids.get(&key) {
                        let kept = policy.update(id, weight, &mut evicted);
                        prop_assert_eq!(kept, model.update(key, weight, &mut model_evicted));
                        if !kept {
                            ids.remove(&key);
                        }
                    } else {
                        let id = policy.insert(key, weight, &mut evicted);
                        prop_assert_eq!(id.is_some(), model.insert(key, weight, &mut model_evicted));
                        if let Some(id) = id {
                            ids.insert(key, id);
                        }
                    }
                }
                Op::Read(key) => {
                    let id = ids.get(&key).copied();
                    prop_assert_eq!(id.is_some_and(|id| policy.access(id)), id.is_some());
                    model.access(key);
                }
                Op::Remove(key) => {
                    let removed = ids.remove(&key).is_some_and(|id| policy.remove(id));
                    prop_assert_eq!(removed, model.remove(key));
                }
                Op::Miss(key) => {
                    policy.record_miss(key);
                    model.sketch.increment(key);
                }
            }
            prop_assert_eq!(evicted_keys(&evicted, &mut ids), model_evicted.into_iter().collect::<HashSet<_>>());
            for segment in SEGMENTS {
                let held: Vec<u64> = policy.hashes(segment).collect();
                let expected: Vec<u64> = model.segments[segment as usize].iter().map(|e| e.0).collect();
                prop_assert_eq!(&held, &expected, "segment {:?}", segment);
                prop_assert_eq!(policy.segment_weight(segment), model.weight_of(segment));
            }
            prop_assert!(policy.weight() <= capacity);
            prop_assert_eq!(policy.len(), ids.len());
            for (&key, &id) in &ids {
                prop_assert_eq!(policy.hash_of(id), Some(key));
            }
        }
    }
}
