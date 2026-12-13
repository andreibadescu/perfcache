# Keep the memory limits under churn

## Why

Both caches promise that their byte limit bounds the memory they really
allocate. Under churn they break it:

- The L1 cache, filled 20 times over with `u64` keys and values, peaked 18.1%
  above its capacity, at 1 MiB and at 16 MiB.
- The L2 server, filled 25 times over with values of 100 to 1,000 bytes, peaked
  2.1% above its limit at 4 MiB and 3.9% above it at 64 MiB.

Both charge every entry a worst-case share of the hash table, the share just after
it doubles. Evictions leave deleted markers in the table, and once those use up
its free slots the table doubles although the live entries would fit. The table
then costs more per entry than the worst case assumed, and it never shrinks.
The existing tests insert into caches that never evict, so they miss it.

## Who benefits

- Anyone sizing perfcache by memory: the limit holds, and no memory goes to a
  table that doubled for nothing.

## What changes

- Both caches account their hash table and eviction policy as actually
  allocated, against the limit, instead of a worst case per entry, and evict when
  those structures grow.
- When deleted markers fill a table whose live entries would still fit, the table
  is rebuilt at the same size instead of doubled. A table grows only when its live
  entries need it and the limit can pay for it.

## Observable outcome

Under churn, real allocations stay at or under the limit in both caches, tables
stop doubling at steady state, and the benchmark's hit rate does not fall.

## Out of scope

Allocator overhead outside the table and policy (for example malloc rounding of
values), entry layout changes and new eviction policies.
