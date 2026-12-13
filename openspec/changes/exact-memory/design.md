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
- **Structures grow together.** When a table grows, the policy reserves its node
  list, free list and frequency sketch for the new table size
  (`Policy::reserve`), so an insert never allocates outside that one step. The
  growth is allowed only if the entries plus the projected table and policy
  (`Policy::allocation_for`) fit the budget. The structures therefore never
  outgrow the budget; a first version that let the policy grow on its own ended
  with structures larger than the budget and no entries.
- **Evicting by count.** When the table cannot grow, entries leave through
  `Policy::evict_one`, which duels the oldest window entry against the main
  area's victim as admission does, so frequent keys are not evicted for room.
- **Sketch growth keeps estimates.** The frequency sketch used to start from
  empty counters when it grew. Its indexes are masked hashes, so it now copies
  its counters into every copy of the larger table and keeps every estimate.
- **Steady-state capacity.** While a shard fills, the budget minus its small
  structures leaves the policy far more capacity than the entries will ever get.
  The window and protected segments, sized from that capacity, were then too
  large, and keys read only during the fill stayed in the window and were lost to
  a later scan (930 of 1,000 hot keys kept instead of 984). The policy's capacity
  is now also capped at the budget times the average entry weight over that
  weight plus the least table and policy cost per entry, the most the entries can
  use once the structures have grown.
- **Concurrency.** The L1 shard already holds its table's write lock and its
  policy lock while inserting; the rebuild and capacity change happen there. Reads
  are unaffected.
- **Limits of the bound.** Memory can exceed the limit only while a table is
  being rebuilt or grown, when the old and new tables both exist. Allocator
  rounding of keys and values is not counted.
- **Recovery.** No persistent state.
