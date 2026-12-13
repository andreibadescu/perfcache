//! L1 hit latency next to `moka`.
//!
//! Every key is resident, so each read is a hit. Reader threads draw keys from a
//! Zipf distribution (s = 0.99) and time each read on its own. A second, untimed
//! pass measures throughput.
//!
//! Run in the development VM: `cargo bench -p perfcache --bench hit_latency`.
//! Set `READERS` (default 8) and `OPS` (timed reads per reader, default 1,000,000).
#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::unwrap_used,
    reason = "a benchmark program: statistics convert counts to f64 and back, and setup errors abort it"
)]

use std::hint::black_box;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

use perfcache::Cache;

const KEYS: u64 = 100_000;
const VALUE_BYTES: usize = 100;
const ZIPF_S: f64 = 0.99;
const SAMPLES_PER_READER: usize = 1 << 20;
const WARMUP_OPS: usize = 200_000;
const THROUGHPUT_OPS: usize = 5_000_000;
const TARGET_P99: Duration = Duration::from_micros(1);

type Value = Arc<[u8]>;

trait Target: Sync {
    fn name(&self) -> &'static str;
    fn read(&self, key: u64) -> Option<Value>;
}

struct Perfcache(Cache<u64, Value>);

impl Target for Perfcache {
    fn name(&self) -> &'static str {
        "perfcache"
    }

    fn read(&self, key: u64) -> Option<Value> {
        self.0.get(&key)
    }
}

struct Moka(moka::sync::Cache<u64, Value>);

impl Target for Moka {
    fn name(&self) -> &'static str {
        "moka 0.12"
    }

    fn read(&self, key: u64) -> Option<Value> {
        self.0.get(&key)
    }
}

struct Report {
    name: &'static str,
    p50: u64,
    p99: u64,
    p999: u64,
    max: u64,
    mops: f64,
}

fn main() {
    let readers = env_or("READERS", 8);
    let ops = env_or("OPS", 1_000_000);
    let value: Value = Arc::from(vec![7u8; VALUE_BYTES]);
    let keys = zipf_keys(readers);

    let perfcache = {
        // Room for the keys' weights four times over, so tables and bookkeeping fit
        // and every key stays resident, as moka's limit of twice the keys allows.
        let probe: Cache<u64, Value> = Cache::builder(0).build();
        let cache = Cache::builder(4 * KEYS * probe.entry_weight(&0, &value)).build();
        (0..KEYS).for_each(|key| assert!(cache.insert(key, value.clone())));
        Perfcache(cache)
    };
    let moka = {
        let cache = moka::sync::Cache::new(2 * KEYS);
        (0..KEYS).for_each(|key| cache.insert(key, value.clone()));
        cache.run_pending_tasks();
        Moka(cache)
    };

    println!(
        "{readers} readers, {ops} timed hits each, {KEYS} keys, {VALUE_BYTES}-byte values, Zipf s = {ZIPF_S}, {} CPUs",
        thread::available_parallelism().map_or(0, usize::from)
    );
    println!("timer resolution about {} ns", timer_resolution());
    let reports: Vec<Report> = [&perfcache as &dyn Target, &moka]
        .into_iter()
        .map(|target| measure(target, &keys, ops))
        .collect();

    println!(
        "\n{:<10} {:>8} {:>8} {:>8} {:>10} {:>10}",
        "cache", "p50 ns", "p99 ns", "p999 ns", "max ns", "Mreads/s"
    );
    for r in &reports {
        println!(
            "{:<10} {:>8} {:>8} {:>8} {:>10} {:>10.1}",
            r.name, r.p50, r.p99, r.p999, r.max, r.mops
        );
    }
    let ours = &reports[0];
    let met = Duration::from_nanos(ours.p99) < TARGET_P99;
    println!(
        "\nTarget: perfcache hit p99 below {} ns with {readers} readers: {} (p99 {} ns)",
        TARGET_P99.as_nanos(),
        if met { "met" } else { "NOT met" },
        ours.p99
    );
}

fn measure(target: &dyn Target, keys: &[Vec<u64>], ops: usize) -> Report {
    let readers = keys.len();
    let start = Barrier::new(readers);
    let mut latencies: Vec<u64> = thread::scope(|s| {
        let handles: Vec<_> = keys
            .iter()
            .map(|keys| {
                let start = &start;
                s.spawn(move || {
                    keys.iter().cycle().take(WARMUP_OPS).for_each(|&k| {
                        black_box(target.read(k));
                    });
                    start.wait();
                    let mut samples = Vec::with_capacity(ops);
                    for &key in keys.iter().cycle().take(ops) {
                        let begin = Instant::now();
                        let found = target.read(key);
                        let elapsed = begin.elapsed();
                        assert!(
                            black_box(found).is_some(),
                            "{} missed key {key}",
                            target.name()
                        );
                        samples.push(u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX));
                    }
                    samples
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    });
    latencies.sort_unstable();
    let at = |q: f64| latencies[((latencies.len() - 1) as f64 * q) as usize];

    let start = Barrier::new(readers + 1);
    let elapsed = thread::scope(|s| {
        for keys in keys {
            let start = &start;
            s.spawn(move || {
                start.wait();
                keys.iter().cycle().take(THROUGHPUT_OPS).for_each(|&k| {
                    black_box(target.read(k));
                });
            });
        }
        start.wait();
        Instant::now()
    })
    .elapsed();
    Report {
        name: target.name(),
        p50: at(0.50),
        p99: at(0.99),
        p999: at(0.999),
        max: *latencies.last().unwrap(),
        mops: (readers * THROUGHPUT_OPS) as f64 / elapsed.as_secs_f64() / 1e6,
    }
}

/// One key sequence per reader, drawn from a Zipf distribution over all keys.
fn zipf_keys(readers: usize) -> Vec<Vec<u64>> {
    let mut cumulative = Vec::with_capacity(KEYS as usize);
    let mut total = 0.0;
    for rank in 1..=KEYS {
        total += 1.0 / (rank as f64).powf(ZIPF_S);
        cumulative.push(total);
    }
    (0..readers as u64)
        .map(|reader| {
            let mut state = 0x9E37_79B9_7F4A_7C15 ^ (reader + 1);
            (0..SAMPLES_PER_READER)
                .map(|_| {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    let target = (state >> 11) as f64 / (1u64 << 53) as f64 * total;
                    cumulative.partition_point(|&c| c < target) as u64
                })
                .collect()
        })
        .collect()
}

fn timer_resolution() -> u128 {
    let mut smallest = u128::MAX;
    for _ in 0..10_000 {
        let start = Instant::now();
        let mut now = Instant::now();
        while now == start {
            now = Instant::now();
        }
        smallest = smallest.min((now - start).as_nanos());
    }
    smallest
}

fn env_or(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}
