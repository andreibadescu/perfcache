# Tasks: tuning guide instead of profiles

## 1. Measurement

- [x] 1.1 Benchmark 16, 64 and 256 shards in the lab and record the decision

## 2. Docs

- [x] 2.1 Write a failing test that every server setting is on the Tuning page, then write the page with the sizing example and client guidance

## 3. Verification

- [x] 3.1 Run `./check`, verify each scenario and record the evidence

## 4. Repairs

- [x] R1 Size the worst case with `--max-connections`, measure the allocator's share and recommend `MALLOC_ARENA_MAX=2`, state the invalidation queue's byte cap, and correct the shard, connection, CPU, timeout and wording details
- [x] R2 Base the allocator allowance on long default-arena runs and do not recommend `MALLOC_ARENA_MAX`, and correct the shards-per-thread sentence

## Evidence

- PASS | Profiles are decided by measurement | scripts/lab run a0c5ee1 with the server at 16, 64 and 256 shards: `perfcache stats` on an empty server, two 10 s `perfcache bench` runs each (server on CPUs 0-1), and scripts/bench latency and efficiency at 512 MiB with bench/compose.yaml edited per run; reports in .artifacts/lab/a0c5ee1cc416-20261214T174948Z/bench/ | fixed memory 12,288, 49,152 and 196,608 bytes; hit rate 75.50%, 75.54% and 75.57% at 512 MiB; throughput 1,349,274 and 1,506,629, 1,403,888 and 1,353,519, 1,286,325 and 1,529,983 requests/s, 0 failed; the open-loop latency runs at 64 and 256 shards showed start lag of 1,996 and 4,743 µs at p999, so the generator was disturbed and latency is not claimed; docs/src/tuning.md states these numbers and why no profile ships
- PASS | Every server setting is on the Tuning page | every_server_setting_is_on_the_tuning_page (perfcache-cli tests/commands.rs) at 03b07e4 | all 11 flags from `perfcache server --help` appear in backticks on docs/src/tuning.md; the test failed against the one-line stub page written first
- PASS | A missing setting fails the check | the same test against the stub page | it failed naming `--listen`, the first flag missing
- PASS | The sizing example follows the documented bound | recomputed in Python at 07843a3 from the server page's formula with --max-connections 400, 32 KiB per typical connection (200 idle subscribed connections measured 13.8 KiB each) and an allocator allowance of 2 times the limit | 12.3125, 6.3125 and 3.5625 MiB per connection for the default limits, --max-frame 2Mi, and --max-value-size 64Ki with --max-frame 256Ki; 1 GiB × 2 plus connections gives 2.006, 6.810, 4.466 and 3.392 GiB, matching the page's 2.01, 6.81, 4.47 and 3.39 GiB
- PASS | R1 | final review at 06e7d52 found B1 (the worst case used 200 connections against the default limit of 1024), B2 (20% for the allocator unsupported; the reviewer measured 1.23 to 1.73 times the accounted memory under churn) and B3 (raising --invalidation-queue has no effect past the 1 MiB byte cap), plus D1 to D5 and risks; fixed at cc53d0d | the example sets --max-connections 400 and sizes the worst case with it; churn measured in the dev container (target/measure/measure.py alloc 6, the reviewer's script: 128 MiB limit, 4 connections, 6 M random writes of 100 to 1,000 bytes) reached 1.456 times with default arenas and 1.195 times with MALLOC_ARENA_MAX=2; in the lab at 06e7d52 perfcache bench ran 1,296,273 to 1,483,778 requests/s with MALLOC_ARENA_MAX=2 against 1,363,433 to 1,459,970 without over 3 alternating runs, and 1,147,980 against 1,145,047 with 1 KiB values and 50% reads, 0 failed; the page recommends it with 1.3 times headroom (1.75 times without), states the invalidation queue's byte cap, the shard-memory rule, busy connections' read buffers, bench's connections, CPU limits rounding down, the heartbeat bound on request_timeout and preStop time, and that latency at 64 and 256 shards was not measured cleanly. ./check exit 0 with 163 tests in 19 suites
- PASS | R2 | recheck at e56be14 left B2 open (with MALLOC_ARENA_MAX=2 the reviewer measured 1.27 to 1.65 times after 16 to 32 M writes, so 1.3 was not supported) and found B4 (MALLOC_ARENA_MAX=2 cost 20 to 35% of throughput with 4 worker threads); fixed at 07843a3 | the page no longer recommends MALLOC_ARENA_MAX and says why; the allowance is 2 times the limit, from two long default-arena runs of the same churn workload that levelled off at 1.741 to 1.747 (reviewer, 26 to 32 M writes) and 1.804 (dev container, target/measure/measure.py alloc 28, 26 to 28 M writes); the example is recomputed; the shards-per-thread sentence is now arithmetic that holds up to 16 CPUs. ./check exit 0 with 163 tests in 19 suites
