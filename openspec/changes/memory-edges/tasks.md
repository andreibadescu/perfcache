# Tasks: close the memory accounting edge cases

## 1. Small caches

- [x] 1.1 Add tests for small capacities and capped shard counts, and confirm they fail
- [x] 1.2 Size the initial sketch to the capacity and cap requested shards at one per 64 KiB

## 2. Growth

- [x] 2.1 Check a table's growth against twice its current allocation, or a first table of 8 buckets, before allocating, and refuse an insert when not even a first table fits, in the L1 shard and the L2 store

## 3. Leftovers

- [x] 3.1 Update the server config's memory-limit doc comment and bound the drain test's readiness wait

## Evidence

- PASS | Small capacity stays within bounds | cargo test -p perfcache --lib small_capacities_stay_within_bounds: capacities 256 B, 1 KiB, 4 KiB, 16 KiB and 64 KiB, default shards and 64 requested, 1,000 inserts of 58-byte entries each | memory_used stayed at or under the capacity when empty and after every insert; before the change the first case failed with 768 bytes used by an empty 256-byte cache, and after the sketch fix alone with 428 bytes after the first insert, until an insert that cannot afford a first table is refused
- PASS | Requested shards are capped for small capacities | cargo test -p perfcache --lib requested_shards_are_capped_for_small_capacities and shard_count_respects_capacity_and_cpus | 128 KiB with 64 requested shards uses 2; 10,000 bytes with 5 requested uses 1 (it used 8 before). ./check passes with 120 tests; hot_keys_survive_a_one_time_scan still keeps 968 of 1,000; perfcache's efficiency suite at c2ec679 gives 75.50% at 512 MiB and 78.75% at 1 GiB, against 75.50% and 78.76% before
