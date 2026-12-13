//! The latency, stampede and efficiency suites.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hdrhistogram::Histogram;
use serde_json::{Value, json};
use tokio::task::JoinSet;

use crate::target::{BoxError, INSTANCES, Target};
use crate::workload::{Rng, Zipf, key_name, value};

pub(crate) const ZIPF_S: f64 = 0.99;
pub(crate) const READ_RATIO: f64 = 0.95;
/// Requests in flight before the open-loop generator declares the target saturated.
const MAX_IN_FLIGHT: usize = 50_000;

#[derive(Debug, Clone)]
pub(crate) struct LatencyRepeat {
    pub p50_us: f64,
    pub p99_us: f64,
    pub p999_us: f64,
    pub max_us: f64,
    pub throughput: f64,
    pub reads: u64,
    pub read_misses: u64,
    pub writes: u64,
    pub errors: u64,
    /// Reads answered in process (perfcache L1 hits), timed without starting a task.
    pub in_process: u64,
    /// How late the generator started requests, a floor for what latency can show.
    pub start_lag_p999_us: f64,
    /// Time from spawning a task to its first run: the harness's own cost of
    /// starting a network request, the same for every target.
    pub floor_p50_us: f64,
    pub floor_p99_us: f64,
}

#[derive(Debug, Clone)]
pub(crate) struct LatencyResult {
    pub keys: u64,
    pub rate: f64,
    pub duration_s: f64,
    pub repeats: Vec<LatencyRepeat>,
}

#[derive(Debug, Clone)]
pub(crate) struct StampedeResult {
    pub readers: usize,
    pub load_ms: u64,
    pub ttl_ms: u64,
    pub method: String,
    pub calls: Vec<u64>,
}

#[derive(Debug, Clone)]
pub(crate) struct EfficiencyResult {
    pub limit_mib: u64,
    pub keys: u64,
    pub requests: u64,
    pub hits: u64,
    /// The most hits any cache could get on this trace.
    pub ceiling_hits: u64,
    /// Writes the target refused because it was out of memory, as Dragonfly does
    /// while it frees space. Cache-aside treats them as not stored.
    pub refused_writes: u64,
    pub memory_used_bytes: u64,
}

pub(crate) struct LatencyOptions {
    pub keys: u64,
    pub rate: f64,
    pub duration: Duration,
    pub repeats: usize,
}

/// Open-loop read latency: requests start on a fixed schedule and latency runs from
/// the scheduled start, so time spent queued behind a slow target is counted.
pub(crate) async fn latency(
    target: Arc<Target>,
    options: &LatencyOptions,
) -> Result<LatencyResult, BoxError> {
    preload(&target, options.keys).await?;
    let zipf = Arc::new(Zipf::new(options.keys, ZIPF_S));
    phase(&target, &zipf, options.rate, Duration::from_secs(2), 0).await?;
    let mut repeats = Vec::new();
    for repeat in 0..options.repeats {
        repeats.push(
            phase(
                &target,
                &zipf,
                options.rate,
                options.duration,
                repeat as u64 + 1,
            )
            .await?,
        );
    }
    Ok(LatencyResult {
        keys: options.keys,
        rate: options.rate,
        duration_s: options.duration.as_secs_f64(),
        repeats,
    })
}

async fn preload(target: &Arc<Target>, keys: u64) -> Result<(), BoxError> {
    let mut tasks = JoinSet::new();
    for key in 0..keys {
        if tasks.len() >= 512 {
            tasks.join_next().await.expect("tasks are running")??;
        }
        let target = target.clone();
        tasks.spawn(async move {
            target
                .set(
                    usize::try_from(key % INSTANCES as u64).expect("below INSTANCES"),
                    &key_name(key),
                    value(key, 0),
                    None,
                )
                .await
        });
    }
    while let Some(done) = tasks.join_next().await {
        done??;
    }
    Ok(())
}

struct Recorder {
    reads: Mutex<Histogram<u64>>,
    writes: Mutex<Histogram<u64>>,
    floor: Mutex<Histogram<u64>>,
    read_misses: AtomicU64,
    errors: AtomicU64,
    in_process: AtomicU64,
}

/// Every this many requests, the generator also measures the cost of starting a task.
const FLOOR_SAMPLE: u64 = 100;

async fn phase(
    target: &Arc<Target>,
    zipf: &Arc<Zipf>,
    rate: f64,
    duration: Duration,
    seed: u64,
) -> Result<LatencyRepeat, BoxError> {
    let recorder = Arc::new(Recorder::new());
    let in_flight = Arc::new(AtomicUsize::new(0));
    let interval = Duration::from_secs_f64(1.0 / rate);
    // A generous head start: starting the generator thread took up to 10 ms, and
    // every request it starts late counts as latency.
    let start = Instant::now() + Duration::from_millis(250);
    let end = start + duration;
    let runtime = tokio::runtime::Handle::current();
    let (target, zipf, generator_recorder, counter) = (
        target.clone(),
        zipf.clone(),
        recorder.clone(),
        in_flight.clone(),
    );
    // The generator runs on its own thread so the schedule does not wait for the
    // runtime's workers. It spins until each start, which costs one CPU.
    let generator = tokio::task::spawn_blocking(move || -> Result<Histogram<u64>, String> {
        let recorder = generator_recorder;
        let mut lag = histogram();
        let mut rng = Rng::new(seed);
        let mut sent: u64 = 0;
        loop {
            let due = start + interval.mul_f64(sent as f64);
            if due >= end {
                return Ok(lag);
            }
            let now = wait_until(due);
            lag.saturating_record(nanos_since(due, now));
            if counter.load(Ordering::Acquire) >= MAX_IN_FLIGHT {
                return Err(format!(
                    "target saturated at {rate} requests/s: {MAX_IN_FLIGHT} requests in flight"
                ));
            }
            let key = zipf.key(rng.unit());
            let read = rng.unit() < READ_RATIO;
            let instance = usize::try_from(sent % INSTANCES as u64).expect("below INSTANCES");
            if sent.is_multiple_of(FLOOR_SAMPLE) {
                let (recorder, counter) = (recorder.clone(), counter.clone());
                counter.fetch_add(1, Ordering::AcqRel);
                let spawned = Instant::now();
                runtime.spawn(async move {
                    Recorder::record(&recorder.floor, spawned);
                    counter.fetch_sub(1, Ordering::AcqRel);
                });
            }
            // An application reads its L1 synchronously, so a hit costs no task.
            if read && target.cached(instance, &key_name(key)) {
                Recorder::record(&recorder.reads, due);
                recorder.in_process.fetch_add(1, Ordering::Relaxed);
            } else {
                let request = Request {
                    instance,
                    key,
                    read,
                    sent,
                    due,
                };
                let (target, recorder, counter) =
                    (target.clone(), recorder.clone(), counter.clone());
                counter.fetch_add(1, Ordering::AcqRel);
                runtime.spawn(async move {
                    request.run(&target, &recorder).await;
                    counter.fetch_sub(1, Ordering::AcqRel);
                });
            }
            sent += 1;
        }
    });
    let lag = generator.await??;
    while in_flight.load(Ordering::Acquire) > 0 {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    Ok(recorder.summary(&lag, start.elapsed()))
}

fn histogram() -> Histogram<u64> {
    Histogram::new_with_bounds(1, 60_000_000_000, 3).expect("valid bounds")
}

/// Nanoseconds from `since` to `now`, at least 1 so the histogram accepts it.
fn nanos_since(since: Instant, now: Instant) -> u64 {
    u64::try_from((now - since).as_nanos())
        .unwrap_or(u64::MAX)
        .max(1)
}

/// Waits until `due` and returns the time it woke.
fn wait_until(due: Instant) -> Instant {
    loop {
        let now = Instant::now();
        if now >= due {
            return now;
        }
        // Sleeps in this VM overshoot by up to 10 ms, so only long waits sleep, and
        // they wake 15 ms early to spin the rest.
        let left = due - now;
        if left > Duration::from_millis(20) {
            std::thread::sleep(left.saturating_sub(Duration::from_millis(15)));
        } else {
            std::hint::spin_loop();
        }
    }
}

/// One request the generator sent over the network.
struct Request {
    instance: usize,
    key: u64,
    read: bool,
    sent: u64,
    due: Instant,
}

impl Request {
    async fn run(self, target: &Target, recorder: &Recorder) {
        let name = key_name(self.key);
        let outcome = if self.read {
            target
                .get(self.instance, &name)
                .await
                .map(|found| found.is_none())
        } else {
            target
                .set(self.instance, &name, value(self.key, self.sent), None)
                .await
                .map(|()| false)
        };
        match outcome {
            Ok(missed) => {
                let histogram = if self.read {
                    &recorder.reads
                } else {
                    &recorder.writes
                };
                Recorder::record(histogram, self.due);
                if missed {
                    recorder.read_misses.fetch_add(1, Ordering::Relaxed);
                }
            }
            Err(_) => {
                recorder.errors.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

impl Recorder {
    fn new() -> Self {
        Self {
            reads: Mutex::new(histogram()),
            writes: Mutex::new(histogram()),
            floor: Mutex::new(histogram()),
            read_misses: AtomicU64::new(0),
            errors: AtomicU64::new(0),
            in_process: AtomicU64::new(0),
        }
    }

    /// Records the time from `since` to now.
    fn record(histogram: &Mutex<Histogram<u64>>, since: Instant) {
        let nanos = nanos_since(since, Instant::now());
        histogram
            .lock()
            .expect("histogram lock")
            .saturating_record(nanos);
    }

    fn summary(&self, lag: &Histogram<u64>, elapsed: Duration) -> LatencyRepeat {
        let reads = self.reads.lock().expect("histogram lock");
        let writes = self.writes.lock().expect("histogram lock");
        let floor = self.floor.lock().expect("histogram lock");
        let us = |nanos: u64| nanos as f64 / 1_000.0;
        LatencyRepeat {
            p50_us: us(reads.value_at_quantile(0.50)),
            p99_us: us(reads.value_at_quantile(0.99)),
            p999_us: us(reads.value_at_quantile(0.999)),
            max_us: us(reads.max()),
            throughput: (reads.len() + writes.len()) as f64 / elapsed.as_secs_f64(),
            reads: reads.len(),
            read_misses: self.read_misses.load(Ordering::Relaxed),
            writes: writes.len(),
            errors: self.errors.load(Ordering::Relaxed),
            in_process: self.in_process.load(Ordering::Relaxed),
            start_lag_p999_us: us(lag.value_at_quantile(0.999)),
            floor_p50_us: us(floor.value_at_quantile(0.50)),
            floor_p99_us: us(floor.value_at_quantile(0.99)),
        }
    }
}

/// 1,000 readers read one hot key across its expiry. perfcache uses `get_or_load`,
/// the others plain cache-aside. Counts calls to the simulated data source.
pub(crate) async fn stampede(
    target: Arc<Target>,
    readers: usize,
    repeats: usize,
) -> Result<StampedeResult, BoxError> {
    let load_time = Duration::from_millis(2);
    let ttl = Duration::from_millis(1_000);
    let mut calls = Vec::new();
    for repeat in 0..repeats {
        let key = format!("hot:{repeat}").into_bytes();
        target.set(0, &key, vec![b'h'; 200], Some(ttl)).await?;
        let seeded = Instant::now();
        for instance in 0..INSTANCES {
            target.get(instance, &key).await?;
        }
        tokio::time::sleep_until((seeded + ttl.saturating_sub(Duration::from_millis(100))).into())
            .await;
        let stop = seeded + ttl + Duration::from_millis(500);
        let counted = Arc::new(AtomicUsize::new(0));
        let mut tasks = JoinSet::new();
        for reader in 0..readers {
            let (target, key, counted) = (target.clone(), key.clone(), counted.clone());
            tasks.spawn(async move {
                while Instant::now() < stop {
                    target
                        .read_through(reader, &key, load_time, ttl, &counted)
                        .await?;
                    tokio::task::yield_now().await;
                }
                Ok::<_, BoxError>(())
            });
        }
        while let Some(done) = tasks.join_next().await {
            done??;
        }
        calls.push(counted.load(Ordering::Relaxed) as u64);
    }
    let method = if matches!(*target, Target::Perfcache { .. }) {
        "get_or_load"
    } else {
        "cache-aside"
    };
    Ok(StampedeResult {
        readers,
        load_ms: 2,
        ttl_ms: 1_000,
        method: method.into(),
        calls,
    })
}

/// Replays a Zipf key trace with cache-aside at one memory limit: warm up, then
/// count hits. A hit is any read answered by the cache, L1 or L2 for perfcache.
pub(crate) async fn efficiency(
    target: Arc<Target>,
    keys: u64,
    limit_mib: u64,
    warm: u64,
    measured: u64,
) -> Result<EfficiencyResult, BoxError> {
    let zipf = Arc::new(Zipf::new(keys, ZIPF_S));
    replay(&target, &zipf, warm, 1).await?;
    let (hits, refused_writes) = replay(&target, &zipf, measured, 2).await?;
    let memory_used_bytes = target.memory_used().await?;
    Ok(EfficiencyResult {
        limit_mib,
        keys,
        requests: measured,
        hits,
        ceiling_hits: ceiling_hits(&zipf, warm, measured),
        refused_writes,
        memory_used_bytes,
    })
}

const REPLAY_WORKERS: u64 = 128;

/// The keys worker `worker` reads in a replay with `seed`, the same sequence `replay` uses.
fn trace(zipf: &Zipf, requests: u64, seed: u64, worker: u64) -> impl Iterator<Item = u64> + '_ {
    let mut rng = Rng::new(seed * 1_000 + worker);
    (0..requests / REPLAY_WORKERS).map(move |_| zipf.key(rng.unit()))
}

/// An unbounded cache misses only a key's first read. Each key first read in the
/// measured phase costs one miss however the workers interleave, so measured
/// requests minus those keys bounds every cache's hits.
fn ceiling_hits(zipf: &Zipf, warm: u64, measured: u64) -> u64 {
    let mut seen = std::collections::HashSet::new();
    for worker in 0..REPLAY_WORKERS {
        seen.extend(trace(zipf, warm, 1, worker));
    }
    let mut requests = 0;
    let mut new_keys = std::collections::HashSet::new();
    for worker in 0..REPLAY_WORKERS {
        for key in trace(zipf, measured, 2, worker) {
            requests += 1;
            if !seen.contains(&key) {
                new_keys.insert(key);
            }
        }
    }
    requests - new_keys.len() as u64
}

/// Whether an error is a cache refusing a write because it is full, which
/// cache-aside treats as not stored rather than as a failure.
fn out_of_memory(error: &BoxError) -> bool {
    let message = error.to_string();
    message.contains("Out of memory") || message.starts_with("OOM")
}

/// Returns the hits and the writes refused for lack of memory.
async fn replay(
    target: &Arc<Target>,
    zipf: &Arc<Zipf>,
    requests: u64,
    seed: u64,
) -> Result<(u64, u64), BoxError> {
    let mut tasks = JoinSet::new();
    for worker in 0..REPLAY_WORKERS {
        let (target, zipf) = (target.clone(), zipf.clone());
        let instance = usize::try_from(worker).expect("fewer workers than usize::MAX");
        tasks.spawn(async move {
            let (mut hits, mut refused) = (0, 0);
            for key in trace(&zipf, requests, seed, worker) {
                let name = key_name(key);
                if target.get(instance, &name).await?.is_some() {
                    hits += 1;
                } else if let Err(e) = target.set(instance, &name, value(key, 0), None).await {
                    if !out_of_memory(&e) {
                        return Err(e);
                    }
                    refused += 1;
                }
            }
            Ok::<_, BoxError>((hits, refused))
        });
    }
    let (mut hits, mut refused) = (0, 0);
    while let Some(done) = tasks.join_next().await {
        let (h, r) = done??;
        hits += h;
        refused += r;
    }
    Ok((hits, refused))
}

impl LatencyResult {
    /// A run with failed requests did not measure the target, for example because it
    /// was lost mid-run. It must be reported as failed, not as a latency.
    pub(crate) fn check_errors(&self) -> Result<(), String> {
        let errors: u64 = self.repeats.iter().map(|r| r.errors).sum();
        if errors == 0 {
            return Ok(());
        }
        let requests: u64 = self
            .repeats
            .iter()
            .map(|r| r.reads + r.writes + r.errors)
            .sum();
        Err(format!(
            "{errors} of {requests} requests failed over {} repeats",
            self.repeats.len()
        ))
    }

    pub(crate) fn to_json(&self) -> Value {
        let repeats: Vec<Value> = self
            .repeats
            .iter()
            .map(|r| {
                json!({
                    "p50_us": r.p50_us, "p99_us": r.p99_us, "p999_us": r.p999_us, "max_us": r.max_us,
                    "throughput": r.throughput, "reads": r.reads, "read_misses": r.read_misses,
                    "writes": r.writes, "errors": r.errors, "start_lag_p999_us": r.start_lag_p999_us,
                    "in_process": r.in_process, "floor_p50_us": r.floor_p50_us, "floor_p99_us": r.floor_p99_us,
                })
            })
            .collect();
        json!({ "keys": self.keys, "rate": self.rate, "duration_s": self.duration_s, "repeats": repeats })
    }
}

impl StampedeResult {
    pub(crate) fn to_json(&self) -> Value {
        json!({ "readers": self.readers, "load_ms": self.load_ms, "ttl_ms": self.ttl_ms, "method": self.method, "calls": self.calls })
    }
}

impl EfficiencyResult {
    pub(crate) fn to_json(&self) -> Value {
        json!({
            "limit_mib": self.limit_mib, "keys": self.keys, "requests": self.requests,
            "hits": self.hits, "ceiling_hits": self.ceiling_hits, "refused_writes": self.refused_writes,
            "memory_used_bytes": self.memory_used_bytes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repeat(errors: u64) -> LatencyRepeat {
        LatencyRepeat {
            p50_us: 1.0,
            p99_us: 2.0,
            p999_us: 3.0,
            max_us: 4.0,
            throughput: 100.0,
            reads: 95,
            read_misses: 0,
            writes: 5,
            errors,
            in_process: 0,
            start_lag_p999_us: 1.0,
            floor_p50_us: 1.0,
            floor_p99_us: 2.0,
        }
    }

    #[test]
    fn failed_requests_fail_the_latency_run() {
        let result = |errors| LatencyResult {
            keys: 10,
            rate: 100.0,
            duration_s: 1.0,
            repeats: vec![repeat(0), repeat(errors)],
        };
        assert_eq!(result(0).check_errors(), Ok(()));
        assert_eq!(
            result(3).check_errors(),
            Err("3 of 203 requests failed over 2 repeats".to_owned())
        );
    }

    #[test]
    fn ceiling_counts_only_first_reads_of_new_keys() {
        // Two keys, almost every read hits key 0.
        let zipf = Zipf::new(2, 4.0);
        let measured = REPLAY_WORKERS * 50;
        let ceiling = ceiling_hits(&zipf, REPLAY_WORKERS * 50, measured);
        // Both keys appear in the warm-up, so every measured read could hit.
        assert_eq!(ceiling, measured);
        // Without a warm-up, at most two first reads miss.
        let cold = ceiling_hits(&zipf, 0, measured);
        assert!((measured - 2..measured).contains(&cold), "{cold}");
    }

    #[test]
    fn only_out_of_memory_refusals_count_as_not_stored() {
        let error = |m: &str| -> BoxError { m.into() };
        assert!(out_of_memory(&error("ERR Out of memory")));
        assert!(out_of_memory(&error(
            "OOM command not allowed when used memory > 'maxmemory'."
        )));
        assert!(!out_of_memory(&error("connection reset by peer")));
    }
}
