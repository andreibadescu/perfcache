# Design: keep the memory limits under churn

- **What an entry weighs.** L1: the key's and value's `Weigh` lengths. L2: the
  key, the value and the value's reference-count header. Their table slots and
  policy nodes are no longer part of the weight.
- **What a shard counts.** Entry weights plus what its table and policy allocate
  (`HashTable::allocation_size`, `Policy::allocation_size`). The policy's capacity
  is the shard's budget minus those allocations. `Policy::set_capacity` lowers
  it and evicts when they grow, and raises it when they don't.
- **Rebuild instead of doubling.** hashbrown grows a table whose free slots are
  used up unless at most half of it is live, and deleted markers use up free slots
  without holding entries. Before inserting into a table with no free slots, the
  shard compares the table it has with a fresh one sized for the live entries plus
  one eighth. If the fresh one is no larger, it moves the entries into it, which
  clears the markers at the cost of one pass per eighth of the table in churn.
  Otherwise the table must grow: if the budget can pay for the larger table it
  grows, and if not the shard evicts the policy's next victims until a table of
  the current size fits, then rebuilds.
- **Concurrency.** The L1 shard already holds its table's write lock and its
  policy lock while inserting; the rebuild and capacity change happen there. Reads
  are unaffected.
- **Limits of the bound.** Memory can exceed the limit only while a table is
  being rebuilt or grown, when the old and new tables both exist. Allocator
  rounding of keys and values is not counted.
- **Recovery.** No persistent state.
