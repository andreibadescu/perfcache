# Design: give the L2 the memory, keep the L1 caches small

- **L1 share.** `perfcache-bench efficiency` takes `--l1-share N`: each of the 4
  L1 caches gets 1/N of the budget and the L2 the rest. N must be at least 5.
  `scripts/bench` passes `BENCH_L1_SHARE`, default 32, and the report states it.
- **Choice.** Duplicated hot keys in every L1 cost the L2 memory, while a smaller
  L1 sends more reads over the network. 1/32 keeps each L1 at 16 MiB (512 MiB) or
  32 MiB (1 GiB), the size the latency suite already uses, and takes most of the
  hit-rate gain.
- **Recovery.** Runs stay stateless.

## Measurements

perfcache alone, full efficiency trace (16,000,000 keys, 8,000,000 measured
requests, ceiling 81.43%), harness at 5b35885, one run per share:

| Each L1 gets | L2 gets | Hit rate at 512 MiB | Hit rate at 1 GiB |
| --- | --- | --- | --- |
| 1/8 | 50% | 72.74% | 75.71% |
| 1/16 | 75% | 74.47% | 77.48% |
| 1/32 | 87.5% | 75.16% | 78.25% |
| 1/64 | 93.75% | 75.46% | 78.62% |
| 1/256 | 98.4% | 75.66% | 78.89% |

Redis reached 74.81% and 79.90% in the reviewed run of `bench-method`. With almost
all memory in the L2 (1/256), perfcache still trails Redis by 1 point at 1 GiB:
its eviction policy does not make up for its per-entry overhead.

## Deferred: exact accounting in the L2 store

Counting each shard's real table and policy allocations against its budget,
instead of a worst-case share per entry, was tried with a store test that fills
4 MiB with 500-byte values. It held 5,308 entries against 5,482 with worst-case
accounting, which looked like a loss. A probe of the real allocations then showed
why: under churn, worst-case accounting itself exceeds the limit, by 2.1% at
4 MiB and 3.9% at 64 MiB. Evictions leave deleted markers in the hash table, and
once they use up its free slots the table doubles even though the live entries
would fit, which costs more than the worst case the per-entry formula assumes.
Exact accounting keeps the limit, so the extra entries were never really
affordable. Fixing both, by accounting exactly and rebuilding the table in place
instead of doubling it when the live entries still fit, is the next change,
`exact-memory`.
