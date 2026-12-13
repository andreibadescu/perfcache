# Design: leaner code, same behaviour

- **`perfcache_core::bounded`.** `Bounded<'a, E>` borrows a `HashTable<E>`, its
  `Policy`, the budget and the slot count, and provides `take_evicted`, `fit` and
  `reserve_one`; `structure()` reports what a table and policy allocate. Entries
  implement `Stored` (hash and policy node). The L1 shard keeps its table and
  policy under separate locks and borrows both while it inserts; the L2 store
  borrows them from its shard. Evicted entries are handed back in a vector, so the
  L1 still drops user values after releasing its locks.
- **Long functions.** Each is split along its natural seams (report sections,
  frame kinds, metric groups, the latency generator), not into arbitrary pieces.
- **Recovery.** No state or behaviour change.
