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

The HTTP port serves `/healthz`, `/readyz` (503 while draining) and `/metrics` in
the Prometheus text format: requests by operation, hits, accounted memory against
the limit, evictions, refused writes, invalidations, resets and bad frames.
`--memory-limit` bounds what the server really allocates for its entries, hash
tables and eviction bookkeeping, and the accounted memory metric reports that
total; allocator overhead on keys and values is not counted.
SIGTERM closes the listener and keeps answering each open connection until it
has sent nothing for 250 ms or closes, so requests still on their way are
answered too. Then the server exits 0, waiting at most the drain timeout.

The protocol is perfcache's own: little-endian, length-prefixed frames with a
request id, so clients pipeline. It is not compatible with Redis clients.
