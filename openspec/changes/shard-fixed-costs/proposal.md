# Count each L1 shard's read buffer

## Why

Every L1 shard allocates a read buffer of 256 records, 2 KiB, that its memory
accounting leaves out: about 3% of a 64 KiB shard, and far more than a small
cache's whole capacity. The final review of `memory-edges` found it.

## Who benefits

- Anyone relying on the L1 capacity to bound its memory, especially small caches.

## What changes

- The read buffer's slots count against the shard's capacity.
- The buffer has one slot per 256 bytes of the shard's budget, between 4 and 256,
  so shards of 64 KiB and more keep 256 slots and small caches still fit.
- The docs name what stays uncounted: each shard's fixed header of a few hundred
  bytes, at most one shard per 64 KiB, and the bookkeeping of loads in progress.

## Observable outcome

`memory_used` includes the read buffers, and every capacity tested by
`memory-edges` still holds, read buffers included.

## Out of scope

Counting in-flight loads, which is transient and proportional to concurrent loads.
