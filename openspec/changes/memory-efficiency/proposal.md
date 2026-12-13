# Give the L2 the memory, keep the L1 caches small

## Why

Under memory pressure perfcache trailed Redis: 72.74% against 74.81% at 512 MiB
and 75.71% against 79.90% at 1 GiB, with a ceiling of 81.43%. The benchmark gave
half of perfcache's budget to 4 L1 caches that hold the same hot keys, so its L2
had half the memory Redis had.

## Who benefits

- Deployments sizing perfcache: the measurement shows how to split memory between
  the L1 caches and the L2.
- Readers of the benchmark, who see a split chosen by measurement and stated in
  the report.

## What changes

- The efficiency suite takes each L1's share of the budget as a setting and
  reports it.
- `scripts/bench` defaults to 1/32 per L1, the share where a measurement over five
  splits stopped gaining much, and the README explains the trade-off.

## Observable outcome

perfcache's hit rate rises at both limits and passes Redis at 512 MiB.

## Out of scope

Changing how the L2 server accounts memory. An attempt at exact accounting is
recorded in the design as a negative result for a later change.
