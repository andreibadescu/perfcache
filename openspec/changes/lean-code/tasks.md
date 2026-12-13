# Tasks: leaner code, same behaviour

## 1. Shared memory rules

- [x] 1.1 Move table growth, rebuild and capacity fitting into `perfcache_core::bounded`, and use it from the L1 shard and the L2 store

## 2. Long functions

- [ ] 2.1 Split the benchmark report, the latency phase, the frame decoder and the metrics renderer, and remove their exceptions

## 3. Verification

- [ ] 3.1 Count the lines removed, rerun the tests and the benchmark, and verify both scenarios

## Evidence

- BLOCKED | Both caches keep their memory guarantees through the shared code | not run | not implemented yet
- BLOCKED | No long-function exceptions remain | not run | not implemented yet
