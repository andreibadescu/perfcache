# perfcache

perfcache is a two-tier cache written in Rust. Each application instance holds a
small in-process cache (L1) that answers reads in nanoseconds. A shared cache
server (L2) sits behind it and pushes invalidations, so a write on one instance
removes stale copies from every other instance within milliseconds.

v1 must prove three results with a benchmark anyone can rerun, against Redis,
Valkey and Dragonfly on the same machine:

1. Read latency (p50, p99, p999) for a skewed workload where a few keys get most reads.
2. Calls avoided to the backing data source when hot keys expire (stampede protection).
3. Hit rate per megabyte of cache memory.

v1 is the tool itself: the L1 cache library, the L2 server with health checks
and Prometheus metrics, the two-tier client and the benchmark harness, all
described in these pages. Plans, specs and evidence for each step are in `openspec/`.

## Not in v1

- A Grafana dashboard and tests on every push. The container image, Helm chart,
  manifest and signed releases are on [Deploy](deploy.md), metrics and logs on
  [Observability](observability.md).

- Redis compatibility. perfcache has its own protocol, client and tools.
- Sharding (v2), replicas with automatic failover (v3).
- Persistence and warm restart (v2).
- A sidecar and bindings for Python, Go and Node over a C interface (v2).
- Authentication, TLS, multi-tenancy, quotas and an admin UI.

## Assumptions

- Development, tests and benchmarks run locally in ARM64 Colima VMs on one Mac.
  Numbers compare systems on the same machine. They are not absolute figures.
  Runs on other hardware (AMD64, Intel, Apple) come later.
- A few milliseconds of staleness after a write is acceptable. TTLs cap the worst case.
- Losing the cache loses no data. Applications can always reload from their source.
