# Tasks: measure what the cache does, not the harness

## 1. Latency

- [ ] 1.1 Time perfcache L1 hits on the generator thread and count the share served in process
- [ ] 1.2 Measure the spawn-to-first-run floor in every repeat and report its p50 and p99

## 2. Hit rate

- [ ] 2.1 Default to 16,000,000 keys and 8,000,000 measured requests in full runs
- [ ] 2.2 Compute the trace ceiling and flag targets below 90% of their limit
- [ ] 2.3 Count out-of-memory write refusals as not stored, and give the latency generator its own CPU

## 3. Report and docs

- [ ] 3.1 Update the report text, the README method, limits and results from one reviewed full run, and the benchmarks spec text
- [ ] 3.2 Verify the four scenarios

## Evidence

- BLOCKED | In-process hits are timed at their own cost | not run | not implemented yet
- BLOCKED | Harness floor is reported | not run | not implemented yet
- BLOCKED | Default trace makes every target evict | not run | not implemented yet
- BLOCKED | Trace that fits in memory is flagged | not run | not implemented yet
