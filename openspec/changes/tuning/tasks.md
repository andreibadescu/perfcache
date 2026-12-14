# Tasks: tuning guide instead of profiles

## 1. Measurement

- [x] 1.1 Benchmark 16, 64 and 256 shards in the lab and record the decision

## 2. Docs

- [x] 2.1 Write a failing test that every server setting is on the Tuning page, then write the page with the sizing example and client guidance

## 3. Verification

- [x] 3.1 Run `./check`, verify each scenario and record the evidence

## 4. Repairs

- [ ] R1 Size the worst case with `--max-connections`, measure the allocator's share and recommend `MALLOC_ARENA_MAX=2`, state the invalidation queue's byte cap, and correct the shard, connection, CPU, timeout and wording details

## Evidence

- PASS | Profiles are decided by measurement | scripts/lab run a0c5ee1 with the server at 16, 64 and 256 shards: `perfcache stats` on an empty server, two 10 s `perfcache bench` runs each (server on CPUs 0-1), and scripts/bench latency and efficiency at 512 MiB with bench/compose.yaml edited per run; reports in .artifacts/lab/a0c5ee1cc416-20261214T174948Z/bench/ | fixed memory 12,288, 49,152 and 196,608 bytes; hit rate 75.50%, 75.54% and 75.57% at 512 MiB; throughput 1,349,274 and 1,506,629, 1,403,888 and 1,353,519, 1,286,325 and 1,529,983 requests/s, 0 failed; the open-loop latency runs at 64 and 256 shards showed start lag of 1,996 and 4,743 µs at p999, so the generator was disturbed and latency is not claimed; docs/src/tuning.md states these numbers and why no profile ships
- PASS | Every server setting is on the Tuning page | every_server_setting_is_on_the_tuning_page (perfcache-cli tests/commands.rs) at 03b07e4 | all 11 flags from `perfcache server --help` appear in backticks on docs/src/tuning.md; the test failed against the one-line stub page written first
- PASS | A missing setting fails the check | the same test against the stub page | it failed naming `--listen`, the first flag missing
- PASS | The sizing example follows the documented bound | recomputed in Python from the server page's formula and 32 KiB per idle connection (200 idle subscribed connections measured 13.8 KiB each in the container) | 12.3125 MiB per connection at the defaults and 6.3125 MiB with --max-frame 2Mi; 1 GiB × 1.2 plus 200 connections gives 1.206, 3.605 and 2.433 GiB, matching the page's 1.21, 3.60 and 2.43 GiB. ./check exit 0 with 163 tests in 19 suites
