# L1 cache

The example is `crates/perfcache/examples/l1.rs`, which `./check` compiles:

```rust
{{#include ../../crates/perfcache/examples/l1.rs}}
```

Expected output (the hit time varies, and the bytes used depend on the number of
shards, here 32 on 6 CPUs):

```text
1000 callers got a value from 1 load
hit Some("profile of user:42") in 1.708µs
1 entry, 90581 of 67108864 bytes used
```

- **Capacity is in bytes.** It bounds what the cache really uses: every entry's
  key and value by their `Weigh` length (`Cache::entry_weight`), plus the hash
  tables, eviction bookkeeping and read buffers as allocated
  (`Cache::memory_used`). A table grows only when its live entries need it and
  the capacity can pay for it, so the bound holds however long the cache churns.
  Not counted: each shard's fixed header of a few hundred bytes (at most one shard
  per 64 KiB) and the bookkeeping of loads in progress. Implement `Weigh` for your
  own types. The cache is split into shards, and one entry may weigh at most what
  a shard has left after its own structures.
- **Eviction** keeps frequently read keys over keys read once (W-TinyLFU). A new
  entry can be refused if it is rarer than the entry it would replace: `insert`
  then returns `false`.
- **`get_or_load`** runs one loader per key at a time. Every waiting caller gets
  its value or its error, and errors are not cached. If the loading caller is
  cancelled, a waiter takes over.
- **Stale-while-revalidate:** after `refresh_after`, `get_or_load` returns the
  current value at once and refreshes it once in the background on the current
  Tokio runtime. Loaders must be `Send + 'static` for that reason.
- **Expiry:** reads never return an entry past its time to live. Tests can pass a
  `ManualClock` to the builder.

## L1 hit latency

`cargo bench -p perfcache --bench hit_latency` on the development VM (6 CPUs),
8 reader threads, 100,000 resident keys, 100-byte values, Zipf s = 0.99, commit
3ef7d5b, 2026-12-12. Each read is timed on its own, with a timer resolution of
about 41 ns.

| Cache | p50 | p99 | p999 | Throughput |
| --- | --- | --- | --- | --- |
| perfcache | 334 ns | 709 ns | 12.6 µs | 10.7 M reads/s |
| moka 0.12 | 416 ns | 3.8 µs | 89.1 µs | 6.9 M reads/s |

The 1 µs p99 target was met. Eight readers on six CPUs share hot values, so the
median includes contention: one reader measures 42 ns at p50. The p999 is the
reader that drains a full read buffer into the eviction policy. These numbers
compare two caches on one machine and are not absolute figures. [Benchmarks](benchmarks.md)
compares perfcache with Redis, Valkey and Dragonfly.
