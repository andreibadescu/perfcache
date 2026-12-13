# Tasks: measure what the cache does, not the harness

## 1. Latency

- [x] 1.1 Time perfcache L1 hits on the generator thread and count the share served in process
- [x] 1.2 Measure the spawn-to-first-run floor in every repeat and report its p50 and p99

## 2. Hit rate

- [x] 2.1 Default to 16,000,000 keys and 8,000,000 measured requests in full runs
- [x] 2.2 Compute the trace ceiling and flag targets below 90% of their limit
- [x] 2.3 Count out-of-memory write refusals as not stored, and give the latency generator its own CPU

## 3. Report and docs

- [x] 3.1 Update the report text, the README method, limits and results from one reviewed full run, and the delta spec
- [x] 3.2 Verify the four scenarios

## Evidence

- PASS | In-process hits are timed at their own cost | scripts/lab run 6858a52 scripts/bench, a full run on a fresh clone started 2026-12-13T15:35:36Z | perfcache: 58.3% of reads served in process, p50 1.5 µs against a harness floor p50 of 16.3 µs, p99 107.5 µs; 29,992 requests/s, 0 errors, start lag p999 10.1 µs
- PASS | Harness floor is reported | same full run, and the first full run at 4392edf | the report shows a harness floor p50 / p99 for every target: 16.3 / 32.8 µs perfcache, 14.3 / 28.8 Redis, 14.3 / 27.2 Valkey, 15.5 / 39.7 Dragonfly. At 4392edf, before the generator had its own CPU, Redis showed a start lag of 1,452 µs and a p999 of 8.3 ms; with the fix its start lag is 10.0 µs and its p999 212.5 µs
- PASS | Default trace makes every target evict | same full run, 16,000,000 keys and 8,000,000 measured requests at 512 MiB and 1 GiB | ceiling 81.43% shown; Redis, Valkey and Dragonfly used 511.9 to 1,024.0 MiB (all at least 99.9% of the limit) and reached 74.81% to 80.43%, all below the ceiling; no row marked; Dragonfly's 1,593,934 and 545,176 out-of-memory refusals counted as not stored instead of failing the suite, as they did at 4392edf; unit tests ceiling_counts_only_first_reads_of_new_keys and only_out_of_memory_refusals_count_as_not_stored pass
- PASS | Trace that fits in memory is flagged | scripts/lab run 4392edf with BENCH_QUICK=1 scripts/bench (50,000 keys, 100,000 requests at 512 MiB) | every target marked "(did not fill its limit)", using 13.7 to 53.4 MiB, with hit rates of 87.73% to 87.75% against a ceiling of 87.76%
