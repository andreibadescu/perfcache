# Design: count each L1 shard's read buffer

- **Size.** `ReadBuffer::new(slots)` takes its size; a shard asks for
  `budget / 256` slots clamped to 4..256. A full buffer is drained by the reader
  that fills it, so a smaller buffer drains more often; at 4 slots that happens
  every 4 reads, which only caches under 1 KiB per shard see.
- **Accounting.** The buffer's slot array is part of a shard's structures, like
  its table and policy, and is fixed for the shard's life.
- **Not counted.** The `Shard` value itself (locks, table and policy headers)
  lives in the cache's shard array and is a few hundred bytes per shard, at most
  one per 64 KiB of capacity, under 1%. In-flight loads live in a separate table
  for as long as a load runs.
- **Recovery.** No persistent state.
