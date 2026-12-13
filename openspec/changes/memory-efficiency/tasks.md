# Tasks: hold more entries in the same memory

## 1. Budget split

- [ ] 1.1 Add `--l1-share` to the efficiency suite and `BENCH_L1_SHARE` to `scripts/bench`, and report the split
- [ ] 1.2 Measure perfcache at several shares at 512 MiB and 1 GiB, record the results in the design and set the default

## 2. Exact accounting

- [ ] 2.1 Account the L2 store's table and policy allocations against each shard's limit and evict when they grow
- [ ] 2.2 Test the limit with real allocations and compare the entry count with worst-case accounting

## 3. Results

- [ ] 3.1 Rerun the full benchmark, update the README results and limits, and verify the scenarios

## Evidence

- BLOCKED | Allocated memory stays under the limit | not run | not implemented yet
- BLOCKED | More entries fit than with worst-case accounting | not run | not implemented yet
- BLOCKED | Report states the L1 share | not run | not implemented yet
