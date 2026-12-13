# Leaner code, same behaviour

## Why

The owner wants less code and better code before distribution. The L1 shard and
the L2 store each carry their own copy of the memory-accounting logic (table
growth, rebuild, capacity fitting), and four functions are long enough that the
strict lints flag them, with exceptions marked for this change.

## Who benefits

- Maintainers: one implementation of the memory rules to read and test, and
  shorter functions.

## What changes

- The shared accounting moves into `perfcache_core::bounded`: a `Bounded` view
  over a table, its policy, the budget and the slot count, used by both caches.
- The four long functions are split into named parts, and their
  `too_many_lines` exceptions are removed.
- Behaviour, public APIs and the benchmark stay the same.

## Observable outcome

Fewer lines in the crates, no `too_many_lines` exceptions, and every test and
benchmark result unchanged.

## Out of scope

New features, performance work and API changes.
