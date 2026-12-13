//! Server counters and their Prometheus text exposition.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

use crate::store::Store;

/// Counters updated by connections.
#[derive(Debug, Default)]
pub struct Metrics {
    /// Open client connections.
    pub connections: AtomicI64,
    /// Client connections accepted since start.
    pub connections_total: AtomicU64,
    /// `GET` requests.
    pub gets: AtomicU64,
    /// `GET` requests that found a value.
    pub hits: AtomicU64,
    /// `SET` requests.
    pub sets: AtomicU64,
    /// `DEL` requests.
    pub dels: AtomicU64,
    /// `PING` requests.
    pub pings: AtomicU64,
    /// Writes refused for exceeding the maximum value size.
    pub values_too_large: AtomicU64,
    /// Connections closed for bad frames.
    pub frame_errors: AtomicU64,
    /// Handshakes refused for an unsupported protocol version.
    pub version_refusals: AtomicU64,
    /// Invalidations written to clients.
    pub invalidations_sent: AtomicU64,
    /// Resets sent to slow subscribers.
    pub resets_sent: AtomicU64,
}

impl Metrics {
    /// Adds one to a counter.
    pub fn inc(counter: &AtomicU64) {
        counter.fetch_add(1, Ordering::Relaxed);
    }

    /// Renders every metric in the Prometheus text format.
    #[expect(clippy::too_many_lines, reason = "split in the lean-refactor change")]
    pub fn render(&self, store: &Store, draining: bool) -> String {
        let mut out = String::new();
        let get = |c: &AtomicU64| c.load(Ordering::Relaxed);
        let mut metric = |name: &str, kind: &str, help: &str, samples: &[(&str, u64)]| {
            let _ = writeln!(out, "# HELP {name} {help}\n# TYPE {name} {kind}");
            for (labels, value) in samples {
                let _ = writeln!(out, "{name}{labels} {value}");
            }
        };
        let connections = u64::try_from(self.connections.load(Ordering::Relaxed)).unwrap_or(0);
        metric(
            "perfcache_connections",
            "gauge",
            "Open client connections.",
            &[("", connections)],
        );
        metric(
            "perfcache_connections_total",
            "counter",
            "Client connections accepted.",
            &[("", get(&self.connections_total))],
        );
        metric(
            "perfcache_requests_total",
            "counter",
            "Requests by operation.",
            &[
                ("{op=\"get\"}", get(&self.gets)),
                ("{op=\"set\"}", get(&self.sets)),
                ("{op=\"del\"}", get(&self.dels)),
                ("{op=\"ping\"}", get(&self.pings)),
            ],
        );
        metric(
            "perfcache_get_hits_total",
            "counter",
            "GET requests that found a value.",
            &[("", get(&self.hits))],
        );
        metric(
            "perfcache_memory_bytes",
            "gauge",
            "Accounted bytes of stored entries.",
            &[("", store.accounted())],
        );
        metric(
            "perfcache_memory_limit_bytes",
            "gauge",
            "Configured memory limit.",
            &[("", store.limit())],
        );
        metric(
            "perfcache_entries",
            "gauge",
            "Stored entries.",
            &[("", store.len() as u64)],
        );
        metric(
            "perfcache_evictions_total",
            "counter",
            "Entries evicted to stay under the memory limit.",
            &[("", store.evictions())],
        );
        metric(
            "perfcache_admission_rejections_total",
            "counter",
            "Writes the eviction policy refused.",
            &[("", store.rejections())],
        );
        metric(
            "perfcache_value_too_large_total",
            "counter",
            "Writes refused for value size.",
            &[("", get(&self.values_too_large))],
        );
        metric(
            "perfcache_frame_errors_total",
            "counter",
            "Connections closed for bad frames.",
            &[("", get(&self.frame_errors))],
        );
        metric(
            "perfcache_version_refusals_total",
            "counter",
            "Unsupported protocol versions refused.",
            &[("", get(&self.version_refusals))],
        );
        metric(
            "perfcache_invalidations_sent_total",
            "counter",
            "Invalidations written to clients.",
            &[("", get(&self.invalidations_sent))],
        );
        metric(
            "perfcache_resets_sent_total",
            "counter",
            "Resets sent to slow subscribers.",
            &[("", get(&self.resets_sent))],
        );
        metric(
            "perfcache_draining",
            "gauge",
            "1 while shutting down.",
            &[("", u64::from(draining))],
        );
        out
    }
}
