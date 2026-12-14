# Design: harden the server and client

- **Deletes.** `Store::delete` takes a version from the global counter whether or
  not the key exists, and the server broadcasts it. The reply keeps
  `NOT_FOUND` with version 0 for an absent key, so the protocol is unchanged. Any
  L1 copy is older than the new version, so every other client drops it.
- **Reply bytes.** Each connection has a semaphore of
  `max(1 MiB, max_value_size + 64 KiB)` permits, one per byte. The reader takes
  permits for each encoded reply (at most the whole budget for one reply) before
  queueing it, and the writer returns them after writing. A client that stops
  reading stops the reader, so its requests stay in the kernel's socket buffers,
  not in server memory. The reply count limit stays as well.
- **Invalidation bytes.** A subscriber tracks the key bytes it has queued. A push
  that would exceed 1 MiB, or the existing count limit, triggers the existing
  reset path instead.
- **Connections.** Accepting over `--max-connections` writes one
  `TOO_MANY_CONNECTIONS` error frame (new code 6) without waiting, closes the
  socket and counts `perfcache_connections_refused_total`. A connection that has
  not completed the handshake within 10 s is closed. Clients that keep a
  connection open after the handshake are unaffected; the two-tier client
  heartbeats anyway.
- **Worst case.** Per connection: the read buffer, reserved exactly up to
  `max_frame` plus 16 KiB while a frame arrives and shrunk afterwards; the request
  being handled, one value of up to `max_value_size` (an oversized `SET` is
  refused from the buffer by its header, without decoding, and a refused value is
  dropped before its error waits); the reply budget, which a `GET` reply takes
  before its value is copied, once, into the reply, and which the writer
  returns only after writing; and 1 MiB of queued invalidations, counting 64
  bytes of bookkeeping each, plus the batch being written, so 2 MiB. That is
  about 12 MiB at the defaults. An idle connection
  costs tens of KiB. The docs give the formula and advise sizing the container
  for it.
- **Accept errors.** The backoff starts at 10 ms and doubles to 1 s, and resets
  after a successful accept. The first error is logged at once, then at most one
  line a second with the number suppressed. Shutdown interrupts the wait.
- **Hashing.** `Store::new` draws a random seed; shard choice and table placement
  use `xxh3(seed, key)`. `perfcache_core::slot` keeps the unseeded slot function
  for future clustering, where every node must agree.
- **Client limits.** The handshake records the welcome's `max_frame` and
  `max_value`. The reader decodes with that `max_frame`. `set` and the write after
  a load refuse a value over `max_value` with `ClientError::Server` carrying the
  value-too-large code, before sending. After a refused write, `get_or_load`
  caches the loaded value in L1 only, as it does during an outage.
- **Refresh.** `Cache` gains a private loader form that is told whether it runs
  for a refresh. The client's refresh calls the loader directly and writes to L2,
  whose invalidation updates the other clients. A miss still reads L2 first.
  If the write fails, the loaded value replaces the stale copy in L1 with
  version 0, unless an invalidation or reset arrived meanwhile; any later
  invalidation removes it. The public `Cache` API is unchanged.
- **Recovery.** No persistent state. The new setting has a default, and older
  clients treat error code 6 as a server error.
