//! Scenarios for bounded memory and frequency-aware eviction.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers fail the test on any setup error"
)]

use std::collections::HashMap;
use std::sync::Barrier;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;

use perfcache::Cache;

/// A value that names its key and write round, with a length that varies by both.
fn value(key: u64, round: u64) -> Vec<u8> {
    let len = 16 + ((key * 7 + round * 13) % 300) as usize;
    let mut value = vec![0xAB; len];
    value[..8].copy_from_slice(&key.to_le_bytes());
    value[8..16].copy_from_slice(&round.to_le_bytes());
    value
}

fn key_of(value: &[u8]) -> u64 {
    u64::from_le_bytes(value[..8].try_into().unwrap())
}

#[test]
fn capacity_is_never_exceeded() {
    const WRITERS: u64 = 16;
    const READERS: usize = 4;
    const KEYS_PER_WRITER: u64 = 2_000;
    let capacity = 1 << 20;
    let cache: Cache<u64, Vec<u8>> = Cache::builder(capacity).build();
    let target = 10 * capacity / WRITERS;
    let done = AtomicBool::new(false);
    let samples = AtomicU64::new(0);
    let start = Barrier::new(usize::try_from(WRITERS).unwrap() + READERS + 1);

    let last_written: Vec<HashMap<u64, Vec<u8>>> = thread::scope(|s| {
        s.spawn(|| {
            start.wait();
            while !done.load(Ordering::Acquire) {
                // Entries plus the cache's own tables and policy, as allocated.
                let size = cache.memory_used();
                assert!(
                    size <= capacity,
                    "memory used {size} exceeds capacity {capacity}"
                );
                samples.fetch_add(1, Ordering::Relaxed);
            }
        });
        for reader in 0..READERS as u64 {
            let (cache, done, start) = (&cache, &done, &start);
            s.spawn(move || {
                start.wait();
                let mut key = reader;
                while !done.load(Ordering::Acquire) {
                    key = key.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1)
                        % (WRITERS * KEYS_PER_WRITER);
                    if let Some(found) = cache.get(&key) {
                        assert_eq!(key_of(&found), key);
                    }
                }
            });
        }
        let writers: Vec<_> = (0..WRITERS)
            .map(|writer| {
                let (cache, start) = (&cache, &start);
                s.spawn(move || {
                    start.wait();
                    let mut last = HashMap::new();
                    let mut written = 0;
                    let mut round = 0;
                    while written < target {
                        for i in 0..KEYS_PER_WRITER {
                            let key = writer * KEYS_PER_WRITER + i;
                            let value = value(key, round);
                            written += cache.entry_weight(&key, &value);
                            cache.insert(key, value.clone());
                            last.insert(key, value);
                        }
                        round += 1;
                    }
                    last
                })
            })
            .collect();
        let last = writers.into_iter().map(|w| w.join().unwrap()).collect();
        done.store(true, Ordering::Release);
        last
    });

    assert!(samples.load(Ordering::Relaxed) > 0);
    let size = cache.memory_used();
    assert!(
        size <= capacity && cache.weighted_size() > capacity / 2,
        "final memory used {size}, weighted size {}",
        cache.weighted_size()
    );
    let mut present = 0;
    for (key, expected) in last_written.iter().flatten() {
        if let Some(found) = cache.get(key) {
            assert_eq!(&found, expected, "key {key} holds an older value");
            present += 1;
        }
    }
    assert_eq!(present, cache.entry_count(), "table and policy disagree");
    println!("{present} entries present, weighted size {size} of {capacity}");
}

#[test]
fn hot_keys_survive_a_one_time_scan() {
    let payload = vec![0u8; 32];
    // A capacity of 2,000 entries, measured with the cache's tables and policy.
    let probe: Cache<u64, Vec<u8>> = Cache::builder(1 << 30).shards(8).build();
    for key in 0..2_000 {
        probe.insert(key, payload.clone());
    }
    let capacity = probe.memory_used();
    let cache: Cache<u64, Vec<u8>> = Cache::builder(capacity).shards(8).build();
    let read = |key: u64| {
        if cache.get(&key).is_none() {
            cache.insert(key, payload.clone());
        }
    };
    for _ in 0..100 {
        (0..1_000).for_each(read);
    }
    (1_000_000..2_000_000).for_each(read);
    let kept = (0..1_000).filter(|key| cache.get(key).is_some()).count();
    println!(
        "{kept} of 1000 hot keys kept with {} shards",
        cache.shard_count()
    );
    assert!(kept >= 950, "only {kept} of 1000 hot keys kept");
}
