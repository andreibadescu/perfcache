# Tasks: keep the memory limits under churn

## 1. Shared

- [ ] 1.1 Add `Policy::set_capacity`, which evicts down to a lower capacity

## 2. L2 server

- [ ] 2.1 Add churn tests for the real allocation bound and the steady table size, and confirm they fail
- [ ] 2.2 Account the store's tables and policies as allocated, rebuild full tables whose entries fit, and grow only when affordable

## 3. L1 cache

- [ ] 3.1 Add the same churn tests to the L1 shard, and confirm they fail
- [ ] 3.2 Account the L1 shard's table and policy as allocated with the same rebuild and growth rules, and update `Cache::entry_weight` and its docs

## 4. Results

- [ ] 4.1 Rerun the full benchmark, update the README (capacity, accounting, results), and verify the scenarios

## Evidence

- BLOCKED | L1 memory stays under its capacity under churn | not run | not implemented yet
- BLOCKED | L1 table stops growing at steady state | not run | not implemented yet
- BLOCKED | Server memory stays under its limit under churn | not run | not implemented yet
- BLOCKED | Server table stops growing at steady state | not run | not implemented yet
