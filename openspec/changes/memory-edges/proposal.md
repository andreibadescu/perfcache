# Close the memory accounting edge cases

## Why

The final review of `exact-memory` found two edges:

- A cache whose shards get less than about 1 KiB each starts above its
  capacity, because every policy starts with a 64-entry frequency sketch
  (768 bytes). `Cache::builder(4096).shards(64)` uses about 48 KiB.
- A table that may grow allocates the larger table before checking that the
  budget can pay for it, and drops it if not: a short allocation above the
  limit on every refused growth.

Two small leftovers go with them: a doc comment that still says the server's
memory limit is accounted per entry, and a drain test that waits for `/readyz`
without a time limit.

## Who benefits

- Anyone creating small caches, and anyone relying on the limit at every moment.

## What changes

- The initial frequency sketch is sized to what the policy's capacity can hold,
  and the L1 builder never gives a shard less than 64 KiB unless the whole cache
  is smaller.
- The affordability check estimates the larger table before allocating it.
- The doc comment and the drain test are fixed.

## Observable outcome

Small caches stay within their capacity from creation, and refused growth
allocates nothing.

## Out of scope

Allocator overhead and the memory taken while a table is rebuilt.
