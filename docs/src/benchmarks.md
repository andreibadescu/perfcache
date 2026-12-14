# Benchmarks

```sh
scripts/lab run HEAD scripts/bench
```

This runs on a clean clone in the lab VM. It compares perfcache with Redis 8.10.4,
Valkey 9.2.1 and Dragonfly 2.1.0 and writes `report.md` and the JSON results to
`.artifacts/lab/COMMIT-TIME/bench/TIME/`. A full run takes about 25 minutes. If
any target fails to start or errors, the report names the target and the reason,
the other targets still run, and the command exits non-zero. Containers are
removed at the end of every run.

| Variable | Effect |
| --- | --- |
| `BENCH_QUICK=1` | Short smoke run of every suite, at 512 MiB only |
| `BENCH_TARGETS`, `BENCH_SUITES`, `BENCH_LIMITS_MIB` | Narrow a run, for example `BENCH_TARGETS='perfcache redis'` |
| `BENCH_BREAK=TARGET` | Make one target fail its health check, to test failure reporting |

The report records the commit and any uncommitted changes, both read before the
build. It also records the host CPU and memory (passed by `scripts/lab`, because
the VM sees a generic CPU), the VM, Docker, the image digests and the limits.

## Method

- **Targets** run one at a time, pinned by digest, each on CPUs 0-1 with 2 GiB,
  on an internal Docker network without outbound access. The harness runs in its
  own container on CPUs 2-4, and CPU 5 is left to the VM. The CPUs are pinned with
  `cpuset`. CFS quotas (`--cpus`) stalled the load generator for 8 ms whenever a
  quota ran out.
- **perfcache** runs as 4 application instances in the harness, each with its own
  L1, sharing one L2 server container. Redis, Valkey and Dragonfly are driven by a
  small pipelined RESP client.
- **Latency:** open loop at 30,000 requests/s for 10 s, Zipf s = 0.99 over
  1,000,000 keys, values of 100 to 1,000 bytes, 95% reads. Latency runs from each
  request's scheduled start, so queueing delay counts. perfcache reads that hit an
  L1 are answered on the generator thread, as an application reads its cache
  (each L1 holds 32 MiB here). Every request that needs the network, for every
  target, starts as a Tokio task, and the report measures that harness floor. The
  generator keeps a CPU to itself. Each run is repeated 5 times; the table shows
  the median and the range of p99.
- **Stampede:** 1,000 readers read one hot key from 100 ms before its 1 s TTL ends
  until 500 ms after, against a simulated data source that takes 2 ms per load.
  perfcache uses `get_or_load`, the others plain cache-aside. Repeated 5 times.
- **Hit rate per MB:** a Zipf trace of 8,000,000 requests over 16,000,000 keys,
  after 4,000,000 warm-up requests, replayed with cache-aside at 512 MiB and 1 GiB.
  It touches about 2 million keys, about 2 GiB of data, so every target evicts. The
  report shows the trace's ceiling (every key's first read misses) and marks a
  target that did not fill its limit. Every target gets the same total budget, so
  perfcache's near caches get no free memory: each of its 4 L1 caches gets 1/32
  of it (`BENCH_L1_SHARE`) and its L2 the remaining 88%. A write a full target
  refuses with an out-of-memory error counts as not stored.

## Results

From one reviewed full run at commit 9f0c50a on 2026-12-13, on an Apple M4 Pro
with 24 GiB (lab VM with 6 CPUs and 10 GiB).

| Target | p50 µs | p99 µs | p999 µs | Data source calls per expiry | Hit rate at 512 MiB | Hit rate at 1 GiB |
| --- | --- | --- | --- | --- | --- | --- |
| perfcache | 1.5 | 102.5 | 144.3 | 4 | 75.50% | 78.76% |
| Redis | 56.6 | 96.0 | 317.4 | 1,000 | 74.81% | 79.90% |
| Valkey | 57.9 | 92.0 | 279.8 | 1,000 | 74.86% | 79.93% |
| Dragonfly | 71.9 | 141.1 | 727.6 | 1,000 | 75.81% | 80.45% |

The trace's ceiling is 81.43%: no cache can do better.

- **Latency:** every target sustained 30,000 requests/s with no errors. 59% of
  perfcache's reads were answered in process, which puts its p50 at 1.5 µs. The
  harness's own cost of starting a network request was 13 to 17 µs at p50 for every
  target, so network latencies are compared on equal terms. perfcache's p99 and
  p999 come from its L2 misses, which take a network round trip like any server's,
  and are level with Redis and Valkey.
- **Stampede:** perfcache called the data source once per application instance,
  4 times per expiry. Plain cache-aside called it once per reader, 1,000 times.
- **Hit rate per MB:** perfcache beats Redis and Valkey at 512 MiB, 75.50% against
  74.81%, and trails them at 1 GiB, 78.76% against 79.90%. Its limit counts its
  entries, tables and eviction bookkeeping as allocated, but not the allocator's
  own overhead, which Redis's `used_memory` includes, so perfcache gets a few
  percent more real memory for the same limit. Its eviction policy keeps the right keys, but each
  entry carries more bookkeeping than in Redis, and the L1 caches repeat the
  hottest keys. Dragonfly refused about 1.6 million writes at 512 MiB rather than
  evict, which acts like admission control, and reached the best hit rate at both
  limits.
- **Splitting the budget:** giving each L1 an eighth of the budget, as earlier runs
  did, cost about 2.5 points at both limits. A larger L1 answers more reads in
  process; a larger L2 holds more distinct keys. The measurement behind the 1/32
  default is in `openspec/` under the `memory-efficiency` change.

## Limits

- The numbers compare systems on one Mac, in one VM, under equal limits. They are
  not absolute figures and say nothing yet about other hardware. CI does not gate
  on wall-clock numbers.
- Network latencies include the harness's cost of starting a Tokio task, shown as
  the harness floor. In-process reads do not pay it, which is the point of a near
  cache, but they still include the generator's own timing, shown as start lag.
- Dragonfly needs at least 256 MiB per thread, 512 MiB with its 2 threads, so the
  limits are 512 MiB and 1 GiB.
- The hit-rate trace is one static Zipf distribution. Workloads whose hot set
  shifts, or with scans, favour different policies.
- perfcache's L1 and L2 split of the budget is a deployment choice. The report
  uses 1/32 per L1 for hit rate; the latency suite gives each L1 32 MiB.
- perfcache's client caches in process. The other targets are used without
  client-side caching, so every read is a network round trip. Their stampede
  numbers are for plain cache-aside. A client with a lock or single-flight would
  also avoid most calls.
