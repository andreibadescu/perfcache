# Design: L2 server and coherence

## Protocol

Little-endian, length-prefixed frames over TCP:

```
u32 length | u8 opcode | u8 flags | u32 request_id | payload
```

- `length` counts every byte after itself. `flags` must be 0 in version 1.
- Client opcodes: `HELLO(version, wants_invalidations)`, `GET`, `SET(ttl, value)`,
  `DEL`, `PING`.
- Server opcodes: `WELCOME`, `REPLY` (status, version, ttl, value),
  `ERROR(code, text)`, `INVALIDATE(batch of key, version)`, `RESET`.
- `WELCOME` answers the handshake with the server's protocol versions, limits and
  a random `run_id` that changes on every server start.
- Decoding is strict: a frame decodes only if re-encoding gives the same bytes.
  The fuzz target runs on stable Rust as a property test that feeds random and
  mutated frames to the decoder, so it needs no nightly toolchain.
- Frames have a configurable maximum length (default 8 MiB). Larger frames,
  unknown opcodes and bad payloads close that connection.
- Every reply carries the request id, so clients can pipeline and match replies.
- Keys map to one of 16,384 slots by `xxh3(key) mod 16384`. v1 has one node that
  owns every slot. v2 adds a slot map to the handshake without changing frames.

A custom protocol over gRPC keeps per-request overhead to a few bytes and lets the
server push invalidations on the same connection.

## L2 server

- Tokio multi-threaded runtime. One task reads and one task writes per connection.
  Writes are batched by draining the outgoing queue before each flush.
- The store is split into lock-sharded maps by slot. Each shard uses the W-TinyLFU
  policy from `perfcache-core` and evicts to stay under its share of the memory
  limit.
- Each write takes the next value of a global `u64` version counter under the
  shard lock, so versions follow the write order per key. The version is stored
  with the entry and returned in replies.
- Writes go through W-TinyLFU admission like reads. When the store is full, a new
  key that is rarer than the main area's victim is refused: the `SET` still
  succeeds with a version, any older value is removed and
  `perfcache_admission_rejections_total` counts it. `GET` misses count towards a
  key's frequency, so keys that clients keep asking for are admitted.
- Expired entries are removed when read and by a background sweep that visits
  one shard every 50 ms.
- On SIGTERM the listener closes, each connection answers every complete request
  already read or waiting in its socket buffer, then closes. `/readyz` returns 503
  while draining. After the drain timeout the remaining connections are closed and
  the process still exits 0.
- Health and metrics are served over HTTP on a separate port: `/healthz`,
  `/readyz`, `/metrics`, by a minimal built-in HTTP/1.1 responder rather than a
  web framework, to keep the dependency tree small.
- Configuration comes from flags and environment variables and is validated at
  start. An invalid value exits non-zero with the setting's name.
- SIGTERM stops the listener, waits for in-flight requests up to the drain timeout
  and exits 0.

Thread-per-core with no shared state (as in Dragonfly) is faster at high core
counts but much harder to build. v1 uses sharded locks and measures. The
`benchmarks` change provides the evidence for revisiting this.

## Coherence

- **Broadcast invalidation.** Every client that asked for invalidations receives
  each write's `(key, version)`. With N application instances, each write costs N
  small messages. That is acceptable for v1. Per-key tracking of readers, which
  costs server memory, is a later option.
- **Batching.** Invalidations join the connection's outgoing queue and leave with
  the next flush, so an idle connection sends them at once and a busy one batches
  them. No timer delay is added.
- **The fetch race.** A client may receive the invalidation for version 8 before
  the reply to an earlier `GET` that returns version 7. The client keeps, per key
  being fetched, the highest invalidated version seen during the fetch. A fetched
  value is inserted into L1 only if its version is higher. The caller still gets
  the value. Invalidations for keys not in L1 and not being fetched are dropped.
- **Own writes.** After a `SET` reply, the writer stores the value in its own L1
  with the returned version and ignores invalidations at or below that version.
- **Slow subscribers.** Each connection's invalidation queue has a limit. Past it,
  the server drops the queue and sends `RESET`, and the client clears its whole L1.
  Invalidations stay dropped until that `RESET` has been written, so a client that
  stays stalled gets one reset per overflow rather than one per write.
- **Versions in L1.** L1 entries keep the version they were fetched or written
  with. An invalidation at version v removes copies older than v and, for a fetch
  in flight, marks results older than v as stale; a result at v or later is the
  value v announced and may be cached. Resets and reconnects bump a generation so
  results from before them are never cached.
- **Deletes.** The server does not echo a client's own invalidation, so a client
  applies its own delete locally with the delete's version.
- **`get_or_load`.** L1 miss, then L2 `GET`, then the application loader. A
  loaded value is written to L2 and cached with the `SET` version. If L2 is
  unreachable the value is cached in L1 only, with version 0, so any later
  invalidation removes it and the next established connection clears it. That
  includes a client's first connection, when it started during an outage.

## Recovery when state is lost

The cache is never the source of truth. Applications can always reload from their
data source, so losing any cache state costs latency, not data.

| Event | Effect | Recovery |
| --- | --- | --- |
| L2 restarts | All L2 entries lost, `run_id` changes | Clients reconnect, clear L1 and refill through their loaders |
| Connection to L2 lost | Invalidations stop arriving | L1 serves until TTL, misses go to loaders, reconnect with capped exponential backoff and jitter, clear L1 on reconnect. A `PING` heartbeat every second replaces a connection that stops answering without closing |
| Slow subscriber | Invalidations dropped | `RESET` clears that client's L1 |
| Application instance restarts | Its L1 is empty | Normal misses |

Staleness is bounded by the TTL in the worst case. Applications choose TTLs knowing that.
