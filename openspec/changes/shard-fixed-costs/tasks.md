# Tasks: count each L1 shard's read buffer

## 1. Read buffer

- [x] 1.1 Add a test that an empty cache's memory includes its read buffers, and confirm it fails
- [x] 1.2 Size the read buffer from the shard's budget and count it in the shard's structures
- [x] 1.3 Document what memory accounting leaves out, and verify both scenarios

## Evidence

- PASS | Read buffers are counted | cargo test -p perfcache --lib read_buffers_are_counted (1 MiB, 16 shards, empty) | before the change memory_used reported 12,288 bytes while the 16 read buffers alone took 32,768; after it memory_used includes them and stays at or under 1 MiB
- PASS | Small caches still fit with their read buffers | cargo test -p perfcache --lib small_capacities_stay_within_bounds (256 B to 64 KiB, default and 64 requested shards, 1,000 overflowing inserts each) | memory_used, read buffers included, never exceeded the capacity; a 256-byte cache gets a 4-slot buffer. ./check passes with 121 tests; hot_keys_survive_a_one_time_scan keeps 972 of 1,000; perfcache's efficiency suite at 780269a gives 75.50% at 512 MiB and 78.75% at 1 GiB, unchanged
