# L2 server

```sh
scripts/dev-vm run cargo run --locked --release -p perfcache-cli -- server --memory-limit 512Mi
```

Every setting is a flag or an environment variable (`--help` lists them), and an
invalid value exits with status 2 naming the setting:

| Flag | Environment variable | Default |
| --- | --- | --- |
| `--listen` | `PERFCACHE_LISTEN` | `0.0.0.0:7470` |
| `--http-listen` | `PERFCACHE_HTTP_LISTEN` | `0.0.0.0:7471` |
| `--memory-limit` | `PERFCACHE_MEMORY_LIMIT` | `256Mi` |
| `--max-value-size` | `PERFCACHE_MAX_VALUE_SIZE` | `1Mi` |
| `--max-frame` | `PERFCACHE_MAX_FRAME` | `8Mi` |
| `--drain-timeout` | `PERFCACHE_DRAIN_TIMEOUT` | `10s` |
| `--invalidation-queue` | `PERFCACHE_INVALIDATION_QUEUE` | `10000` |
| `--shards` | `PERFCACHE_SHARDS` | `64` |
| `--max-connections` | `PERFCACHE_MAX_CONNECTIONS` | `1024` |
| `--handshake-timeout` | `PERFCACHE_HANDSHAKE_TIMEOUT` | `10s` |
| `--log-format` | `PERFCACHE_LOG_FORMAT` | `text` (or `json`, see [Observability](observability.md)) |

The HTTP port serves `/healthz`, `/readyz` (503 while draining) and `/metrics` in
the Prometheus text format: connections and refused connections, requests by
operation, hits, accounted memory against the limit, evictions, refused writes,
invalidations, resets and bad frames.
`--memory-limit` bounds what the server really allocates for its entries, hash
tables and eviction bookkeeping, and the accounted memory metric reports that
total; allocator overhead on keys and values is not counted.
SIGTERM closes the listener and keeps answering each open connection until it
has sent nothing for 250 ms or closes, so requests still on their way are
answered too. Then the server exits 0, waiting at most the drain timeout.

The protocol is perfcache's own: little-endian, length-prefixed frames with a
request id, so clients pipeline. It is not compatible with Redis clients.

## Trust model

perfcache has no authentication and no TLS. Any client that can reach the client
port can read, overwrite and delete every key. Run it only where trusted clients
alone can reach it: a private network, a Kubernetes namespace with a
NetworkPolicy, or loopback. The HTTP port exposes health and metrics, not data.

## Memory

`--memory-limit` bounds the entries. Connections need memory on top of it, and
each one is bounded:

- its read buffer: up to `--max-frame`, and 16 KiB of slack counted with the
  small buffers below, while a large request arrives, given back once it has
  been handled;
- the request it is handling: one value of up to `--max-value-size`, or a key
  of up to 64 KiB. A write over the value limit is refused straight from the
  read buffer, without a copy. A frame only servers send, or anything but
  `HELLO` before the handshake, is refused as soon as its 10-byte header
  arrives, and the connection closed;
- its replies waiting to be written: at most the larger of 1 MiB and
  `--max-value-size` plus 64 KiB. A client that stops reading stops its
  connection's reader, so its requests wait in the kernel's socket buffers;
- its invalidations: at most `--invalidation-queue` entries and 1 MiB of keys
  and bookkeeping queued, after which the client gets a reset and clears its
  L1, plus up to as much again being written. Writes racing on many threads
  can overshoot the queue by a key each;
- a few small buffers: 256 KiB covers them.

So the server stays below `memory-limit + max-connections × (max-frame +
max-value-size + max(1 MiB, max-value-size + 64 KiB) + 2 MiB + 256 KiB)`, plus
what the allocator keeps of memory freed. At the defaults a connection can hold
about 12.3 MiB at worst and an idle one tens of KiB. Size the process for the
busy case you expect, and lower `--max-frame` and `--max-connections` to tighten
the bound. A connection over `--max-connections`
receives a `TOO_MANY_CONNECTIONS` error and is closed. One that sends no `HELLO`
within `--handshake-timeout` is closed. After failing to accept a connection, for
example out of file descriptors, the server waits up to 1 s before trying again
and logs at most one such line a second per listener.
