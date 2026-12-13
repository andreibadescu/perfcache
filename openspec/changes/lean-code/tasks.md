# Tasks: leaner code, same behaviour

## 1. Shared memory rules

- [x] 1.1 Move table growth, rebuild and capacity fitting into `perfcache_core::bounded`, and use it from the L1 shard and the L2 store

## 2. Long functions

- [x] 2.1 Split the benchmark report, the latency phase, the frame decoder and the metrics renderer, and remove their exceptions

## 3. Verification

- [x] 3.1 Count the lines removed, rerun the tests and the benchmark, and verify both scenarios

## Evidence

- PASS | Both caches keep their memory guarantees through the shared code | scripts/dev-vm run ./check at 8773c6f; scripts/lab run 8773c6f with perfcache's efficiency suite and a quick full benchmark | ./check exit 0 with 121 tests in 18 suites, including the unchanged L1 and L2 churn, steady-table, small-capacity and read-buffer tests; perfcache hit 75.50% at 512 MiB and 78.75% at 1 GiB, the same as the reviewed run at 780269a; the quick benchmark ran all 12 suite runs with exit 0 and no errors; a report regenerated from the 9f0c50a results differs from the stored one only in the wording changed on purpose by exact-memory
- PASS | No long-function exceptions remain | rg too_many_lines crates at 8773c6f, and ./check | no matches, and the strict lint set passes; the report renderer, latency phase, frame decoder and metrics renderer are split into named parts. Size across crates from b8843fe's parent: 428 lines removed and 468 added; the shared memory rules removed about 180 net lines and the splits added signatures and docs
