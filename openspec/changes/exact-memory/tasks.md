# Tasks: keep the memory limits under churn

## 1. Shared

- [x] 1.1 Add `Policy::set_capacity`, `reserve`, `allocation_for` and `evict_one`, and keep the frequency sketch's estimates when it grows

## 2. L2 server

- [x] 2.1 Add churn tests for the real allocation bound and the steady table size, and confirm they fail
- [x] 2.2 Account the store's tables and policies as allocated, rebuild full tables whose entries fit, and grow only when affordable

## 3. L1 cache

- [x] 3.1 Add the same churn tests to the L1 shard, and confirm they fail
- [x] 3.2 Account the L1 shard's table and policy as allocated with the same rebuild and growth rules, cap the policy at what the entries could ever use, add `Cache::memory_used`, and update `Cache::entry_weight` and its docs

## 4. Results

- [x] 4.1 Rerun the full benchmark, update the README (capacity, accounting, results), and verify the scenarios

## Evidence

- PASS | L1 memory stays under its capacity under churn | cargo test -p perfcache --lib memory_stays_under_the_capacity_under_churn (shards of 1 MiB and 16 MiB written 20 times over); and a probe of the code before this change | entry weights plus the shard's real table and policy allocations stayed at or under the capacity at every sample; the old code fails the same test (1,291,272 bytes at 1 MiB) and, with its own worst-case weights, peaked 18.1% over its capacity at both sizes
- PASS | L1 table stops growing at steady state | cargo test -p perfcache --lib table_stops_growing_at_steady_state (4 MiB shard, writes of 2 and 20 times its capacity) | equal table allocation after 2 and 20 times; the old code grew from 12,845,064 to 51,380,232 bytes. hot_keys_survive_a_one_time_scan keeps 968 of 1,000 hot keys in every run (old code 984), with 445 instead of 250 entries per shard in the same memory; it dropped to about 930 until the policy's capacity was capped at what the entries could ever use
- PASS | Server memory stays under its limit under churn | cargo test -p perfcache-server --lib accounted_size_stays_under_the_limit (4 MiB and 64 MiB, written 25 times over with values of 100 to 1,000 bytes); and the same probe on the code before and after this change | allocations never exceeded the limit and accounted() equalled the real total at every sample; before, real allocations peaked 2.1% over at 4 MiB and 3.9% over at 64 MiB; after, they stayed at the limit and the store held 6,358, 92,352 and 370,559 entries at 4, 64 and 256 MiB against 5,463, 82,360 and 329,666 before (12% to 16% more)
- PASS | Server table stops growing at steady state | cargo test -p perfcache-server --lib table_stops_growing_at_steady_state (8 MiB, 500-byte values, writes of 2 and 20 times the limit) | equal table allocation; the old code doubled from 1,065,024 to 2,129,984 bytes. ./check passes with 118 tests; full benchmark at 9f0c50a (started 2026-12-13T17:17:21Z): perfcache 75.50% at 512 MiB and 78.76% at 1 GiB, up from 75.16% and 78.25%, exit 0, no failed targets
