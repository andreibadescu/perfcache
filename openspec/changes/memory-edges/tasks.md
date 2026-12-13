# Tasks: close the memory accounting edge cases

## 1. Small caches

- [ ] 1.1 Add tests for small capacities and capped shard counts, and confirm they fail
- [ ] 1.2 Size the initial sketch to the capacity and cap requested shards at one per 64 KiB

## 2. Growth

- [ ] 2.1 Check a table's growth against twice its current allocation before allocating, in the L1 shard and the L2 store

## 3. Leftovers

- [ ] 3.1 Update the server config's memory-limit doc comment and bound the drain test's readiness wait

## Evidence

- BLOCKED | Small capacity stays within bounds | not run | not implemented yet
- BLOCKED | Requested shards are capped for small capacities | not run | not implemented yet
