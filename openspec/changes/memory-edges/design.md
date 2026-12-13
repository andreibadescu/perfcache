# Design: close the memory accounting edge cases

- **Initial sketch.** `Policy::new` sizes its first sketch for at most
  `capacity / 1024` entries, between 1 and 64. A 1 KiB policy starts with a
  one-word sketch (16 bytes); policies of 64 KiB and more start as before. The
  sketch grows with the table as it already does.
- **Shards.** `CacheBuilder::shards` becomes an upper bound: the cache uses at most
  `capacity / 64 KiB` shards (at least one), as the default already does, so an
  explicit count cannot split a small capacity into shards too small to hold
  anything.
- **Growth estimate.** A growing table doubles its buckets (the live entries plus
  an eighth need at most 9/7 of the current slots, which rounds up to the next
  power of two). Its allocation is therefore at most twice the current one, and
  the check uses that bound. Only an affordable growth allocates. An empty table's
  first allocation is bounded by 8 buckets, and when the budget cannot pay even
  for that, the insert is refused instead of allocating a table the shard cannot
  afford.
- **Recovery.** No persistent state.
