# Tasks: benchmarks

## 1. Harness

- [ ] 1.1 Compose file for Redis, Valkey and Dragonfly pinned by digest with equal limits, health checks and an internal network
- [ ] 1.2 Add `perfcache-bench` with an open-loop load generator, HdrHistogram and a Zipf workload
- [ ] 1.3 Failed-target handling, cleanup and non-zero exit

## 2. Suites

- [ ] 2.1 Latency suite and report with environment details
- [ ] 2.2 Stampede suite with a simulated data source
- [ ] 2.3 Efficiency suite for hit rate per MB

## 3. Documentation

- [ ] 3.1 Document the benchmark command, method and limits, and add the summary of one run to the README

## Evidence

- BLOCKED | Latency report compares all targets | not run | not implemented yet
- BLOCKED | Stampede report counts data source calls | not run | not implemented yet
- BLOCKED | Hit rate per MB report | not run | not implemented yet
- BLOCKED | Unavailable target is reported, not hidden | not run | not implemented yet
