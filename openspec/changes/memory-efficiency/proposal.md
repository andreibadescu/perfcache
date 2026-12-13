# Hold more entries in the same memory

## Why

Under memory pressure perfcache trailed Redis: 72.74% against 74.81% at 512 MiB
and 75.71% against 79.90% at 1 GiB, with a ceiling of 81.43%. Two costs explain
it, and neither is the eviction policy:

- The benchmark gave half of perfcache's budget to 4 L1 caches that hold the same
  hot keys, so its L2 had half the memory Redis had.
- The L2 server charges every entry its share of the table and policy as if both
  had just doubled, about 260 bytes, although on average they are half full.

## Who benefits

- Deployments that size perfcache by memory: more entries per byte, the same hard limit.
- Readers of the benchmark, who see a budget split chosen by measurement.

## What changes

- The L2 server counts its table and policy as they are actually allocated,
  against the limit, instead of a worst case per entry. When they grow, it evicts
  to stay within the limit.
- The benchmark takes the L1 share as a setting and uses the split that a
  measurement over several shares shows to be best, with the measurement in the
  design and the setting in the report.

## Observable outcome

At the same limits the L2 server holds more entries while its allocated memory
stays under the limit, and perfcache's hit rate at 512 MiB and 1 GiB rises.

## Out of scope

The L1 cache's accounting, entry layout changes, and new eviction policies.
