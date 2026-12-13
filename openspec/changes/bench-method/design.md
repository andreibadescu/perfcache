# Design: measure what the cache does, not the harness

- **In-process reads.** For perfcache, the generator first calls
  `Client::cached(key)`, the synchronous L1 lookup an application uses. A hit is
  timed from the scheduled start and recorded at once. A miss, a write, and every
  request to the RESP targets start a Tokio task as before. The lookup takes well
  under a microsecond against an interval of 33 µs at 30,000 requests/s, so the
  schedule is unaffected; the start-lag column would show it if not.
- **Harness floor.** Each repeat also spawns an empty task every 100 requests and
  records the time from spawn to first poll. The report shows its p50 and p99 next
  to the latencies: anything a network request reports near that floor is the
  harness, for every target alike.
- **Trace size.** 16,000,000 keys and 8,000,000 measured requests (plus 4,000,000
  warm-up) touch about 2 million keys, about 2.1 GiB in Redis, so every target
  evicts at both limits. A full run takes about 30 minutes longer.
- **Ceiling.** The harness regenerates the same key sequence without a target and
  counts the measured requests whose key was seen before, in the warm-up or
  earlier in the measured phase. That count over all measured requests is the
  best hit rate any cache could reach.
- **Flag.** A RESP target whose `used_memory` stays below 90% of its limit did not
  have to evict. The report marks that row, so a too-small trace (for example a
  quick run) cannot pass as an eviction result.
- **Generator CPU.** The first full run showed Redis with a 1.5 ms start lag and
  an 8.3 ms p999: the harness ran 3 Tokio workers and the spinning generator on its
  3 pinned CPUs. The latency suite now runs one worker fewer than the CPUs it has.
- **Refused writes.** In the same run Dragonfly answered writes with `ERR Out of
  memory` once full, and the harness counted the suite as failed. A cache that
  refuses to store a value is behaving like a cache, as perfcache's admission
  policy does, so the efficiency suite counts out-of-memory refusals separately
  and treats them as not stored. Any other error still fails the suite.
- **Recovery.** Runs stay stateless.
