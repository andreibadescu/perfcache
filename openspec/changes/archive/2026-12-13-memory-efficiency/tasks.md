# Tasks: give the L2 the memory, keep the L1 caches small

## 1. Budget split

- [x] 1.1 Add `--l1-share` to the efficiency suite and `BENCH_L1_SHARE` to `scripts/bench`, and report the split
- [x] 1.2 Measure perfcache at several shares at 512 MiB and 1 GiB, record the results in the design and set the default

## 2. Results

- [x] 2.1 Rerun the full benchmark, update the README results and limits, and verify the scenario

## Evidence

- PASS | Report states the L1 share | scripts/lab run 4c1fa2c scripts/bench, a full run started 2026-12-13T16:29:41Z with the default BENCH_L1_SHARE | the report says "perfcache gives each of its 4 application L1 caches 1/32 of it and its L2 the rest, 88%"; the JSON records l1_share 32 and l1_bytes 16 MiB and 32 MiB; perfcache reached 75.16% at 512 MiB and 78.25% at 1 GiB, matching the 1/32 row of the split measurement (75.16% and 78.25%) and up from 72.74% and 75.71% at 1/8; exit 0, no failed targets, no containers left
