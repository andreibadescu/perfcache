# Design: hold more entries in the same memory

- **Exact accounting.** Each entry weighs its key and value, the value's
  reference-count header, its table slot at the current load and its sketch share,
  not a worst-case slot. Each shard also tracks what its table and policy actually
  allocate beyond that, and gives the policy a capacity of its share of the limit
  minus that. When the table grows, the capacity drops and the policy evicts until
  the shard fits. Memory can exceed the limit only during a resize, while the old
  and new tables both exist, as before.
- **Metric.** `perfcache_memory_bytes` reports entry weights plus that structural
  allocation, so it is what the limit bounds.
- **L1 share.** `perfcache-bench efficiency` takes `--l1-share N`: each of the 4
  L1 caches gets 1/N of the budget and the L2 the rest. `scripts/bench` sets the
  default after measuring perfcache at several shares at both limits. The
  measurement and the choice are recorded below.
- **Recovery.** No persistent state. A wrong accounting shows as an over-limit
  sample in the store test, and reverting restores the old weights.

## Measurements

To be filled in by task 1.2.
