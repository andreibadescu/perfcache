# Tasks: benchmarks

## 1. Harness

- [x] 1.1 Compose file for Redis, Valkey and Dragonfly pinned by digest with equal limits, health checks and an internal network
- [x] 1.2 Add `perfcache-bench` with an open-loop load generator, HdrHistogram and a Zipf workload
- [x] 1.3 Failed-target handling, cleanup and non-zero exit

## 2. Suites

- [x] 2.1 Latency suite and report with environment details
- [x] 2.2 Stampede suite with a simulated data source
- [x] 2.3 Efficiency suite for hit rate per MB

## 3. Documentation

- [x] 3.1 Document the benchmark command, method and limits, and add the summary of one run to the README

## Evidence

- PASS | Latency report compares all targets | scripts/lab run eddf432 scripts/bench, a full run on a fresh clone in a new lab VM, started 2026-12-13T01:15:49Z | exit 0; p50, p99, p999 and throughput for all 4 targets at 29,992 requests/s with 0 errors (perfcache 20.8, 106.7, 438.8 µs; Redis 57.1, 100.7, 565.2 µs); environment table lists the 4 image digests, the cpuset and memory limits, host Apple M4 Pro 24 GiB, 6 CPUs in the VM and commit eddf43207e6a11d9d084f8b7d93d25b6e25d67dc without an uncommitted-changes mark
- PASS | Stampede report counts data source calls | same full run, 1,000 readers across a 1 s TTL expiry with a 2 ms data source, 5 repeats | perfcache get_or_load 4 calls per expiry (one per application instance, range 4–4); Redis, Valkey and Dragonfly cache-aside 1,000 each (range 1000–1000)
- PASS | Hit rate per MB report | same full run, Zipf trace of 2,000,000 requests over 4,000,000 keys at 512 MiB and 1 GiB | hit rate, used MiB and hit rate per configured and per used MiB for all 4 targets at both limits; perfcache used 512.0 and 1024.0 MiB, its 4 L1 caches plus L2; perfcache 77.36% and 80.43%, the RESP targets 80.46% at both, the trace ceiling (390,743 compulsory misses)
- PASS | Unavailable target is reported, not hidden | scripts/lab run eddf432 with BENCH_BREAK=valkey BENCH_QUICK=1 scripts/bench, then docker ps -aq and docker network ls in the lab VM | bench exit 1; valkey marked failed in all 3 suites with "container failed its health check: ... exited (3); logs: valkey-1 / broken on purpose", table rows aligned; perfcache, Redis and Dragonfly ran; 0 containers and 0 bench networks left; lab VM deleted
