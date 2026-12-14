# Tuning

The defaults suit a server on a private network with a few hundred application
connections. This page says when to change each setting, how to size a
deployment, and how to size the client. The memory figures build on the bound on
the [L2 server](server.md#memory) page.

## Why there are no profiles

Presets such as `latency`, `balanced` and `memory` were considered, to ship only
if the benchmark showed each does what its name says. The one internal knob such
presets could vary is the shard count, and in the lab (the
[benchmark](benchmarks.md) setup, commit a0c5ee1) it makes no difference worth a
name:

| `--shards` | Fixed memory | Hit rate at 512 MiB | `perfcache bench` throughput, 2 runs |
| --- | --- | --- | --- |
| 16 | 12 KiB | 75.50% | 1.35 and 1.51 M requests/s |
| 64 (default) | 48 KiB | 75.54% | 1.40 and 1.35 M requests/s |
| 256 | 192 KiB | 75.57% | 1.29 and 1.53 M requests/s |

The throughput differences are run-to-run noise. Open-loop latency at 64 and 256
shards was not measured cleanly (the load generator itself lagged in those runs),
and with only 2 server CPUs the runs cannot show the lock contention more shards
would relieve on a larger machine; the default of 64 still leaves four or more
shards per worker thread on machines of up to 16 CPUs. What does trade latency against memory is how much memory each tier
gets and how much each connection may hold, and those depend on the deployment,
so this page explains them instead.

## Server settings

| Setting | Default | Change it when |
| --- | --- | --- |
| `--memory-limit` | `256Mi` | Always: set it to the memory you give the cache, sized as below. Hit rate grows with it until the working set fits. Each shard gets `memory-limit / shards` and must hold the largest entry, so below about 70 MiB at the default limits lower `--shards`; the server says so at start |
| `--max-value-size` | `1Mi` | Values are larger, or much smaller. Raise `--max-frame` with it: a frame must hold the value, a 64 KiB key and 20 bytes. Lowering it lowers the worst case below |
| `--max-frame` | `8Mi` | You run many connections: each may hold up to this much while a request arrives, so `2Mi` halves the worst case with the default value limit |
| `--max-connections` | `1024` | Always: set it to the connections you expect with headroom for restarts, because it multiplies the worst case below. Each two-tier `Client` keeps one connection; each CLI command one, except `perfcache bench`, which opens `--connections` |
| `--handshake-timeout` | `10s` | Rarely. It frees slots held by connections that never speak |
| `--invalidation-queue` | `10000` | Rarely. A subscriber's queue is also capped at 1 MiB, counting each key plus 64 bytes, so it never holds more than `1 MiB / (key length + 64)` entries: raising the setting helps only for keys under about 40 bytes. Past either cap the client gets a reset and clears its L1, which costs L2 reads but no stale data |
| `--drain-timeout` | `10s` | Keep it below the time your orchestrator waits after SIGTERM, less any `preStop` hook, such as Kubernetes' `terminationGracePeriodSeconds` (30 s by default) |
| `--shards` | `64` | Leave it, unless a small `--memory-limit` or large values need fewer: see `--memory-limit` |
| `--log-format` | `text` | Use `json` where a log collector parses the lines; see [Observability](observability.md) |
| `--listen` | `0.0.0.0:7470` | Bind to a private address. There is no authentication: see the [trust model](server.md#trust-model) |
| `--http-listen` | `0.0.0.0:7471` | Bind health and metrics where your probes and Prometheus reach them |

The server starts one worker thread per CPU it may use, and it honours a
container's CPU quota, rounding a fractional limit down, to at least one. Without
a limit it starts one thread per CPU of the node. On two CPUs it served the
benchmark's 30,000 requests/s and about 1.4 M requests/s closed-loop from
`perfcache bench`, so request and limit whole CPUs, two to start with.

## Sizing a deployment

Start from the working set: the bytes of keys and values you want cached, plus
about 200 to 250 bytes of bookkeeping per entry (10,000 entries of 100-byte
values accounted 3.0 MB in the lab). Set `--memory-limit` to that, or to what you
can afford. The process then needs more than the limit:

- **The allocator.** glibc keeps memory freed by evicted entries in its arenas.
  After filling, resident memory was about 1.1 times the accounted entries. When
  entries are replaced continually it climbs: with random writes of 100 to
  1,000-byte values (128 MiB limit, 4 connections) it reached 1.5 times after 6
  million writes and levelled off between 1.74 and 1.80 times after 26 million
(two runs). Allow twice
  the limit for a cache that churns. Capping glibc's arenas with
  `MALLOC_ARENA_MAX=2` lowered this in some runs, but not reliably, and cost 20
  to 35% of throughput with 4 worker threads, so it is not recommended.
- **Connections, typically:** an idle connection holds about 14 KiB (measured
  with 200 subscribed connections). A connection keeps a read buffer as large as
  the largest request it has sent, up to 1 MiB, so count 32 KiB each with small
  values and up to 1 MiB each with large ones.
- **Connections, at worst:** `max-connections × (max-frame + max-value-size +
  max(1 MiB, max-value-size + 64 KiB) + 2 MiB + 256 KiB)`, the bound on the
  [L2 server](server.md#memory) page, about 12.3 MiB per connection at the default
  limits, reached only by clients that send large frames and stop reading.

For example, a 1 GiB working set that churns, with values up to a few KiB, 200
application connections and `--max-connections 400`:

| | Memory |
| --- | --- |
| `--memory-limit` | 1 GiB |
| Typical: 1 GiB × 2 + 200 × 32 KiB | about 2.01 GiB |
| Worst case at the default frame and value limits: 1 GiB × 2 + 400 × 12.3125 MiB | about 6.81 GiB |
| Worst case with `--max-frame 2Mi`: 1 GiB × 2 + 400 × 6.3125 MiB | about 4.47 GiB |
| Worst case with `--max-value-size 64Ki --max-frame 256Ki`: 1 GiB × 2 + 400 × 3.5625 MiB | about 3.39 GiB |

Request the typical figure and set the limit at the worst case for the limits you
choose, lowering `--max-frame`, `--max-value-size` or `--max-connections` until
that is a limit you accept. A container over its limit is killed, and every
client clears its L1 when it reconnects.

## Client settings

`ClientConfig` in each application:

| Field | Default | Guidance |
| --- | --- | --- |
| `l1_capacity` | 64 MiB | The latency trade-off. A read from L1 takes under a microsecond (334 ns at p50 in the [L1 benchmark](l1-cache.md#l1-hit-latency)); a read from L2 is a network round trip, tens of microseconds (Redis's p50 was 57 µs in the [comparison benchmark](benchmarks.md)). Size L1 to the hot keys. A larger L1 repeats more of what L2 holds: in the benchmark, giving each of 4 L1 caches 1/8 of the total budget instead of 1/32 cost about 2.5 points of hit rate at the same total |
| `time_to_live` | 5 min | The worst-case staleness if an invalidation is lost, for example across a reconnect race. Shorter means fresher and more L2 reads |
| `refresh_after` | none | Set it below `time_to_live` for keys read often, so `get_or_load` refreshes them in the background instead of making a caller wait at expiry |
| `request_timeout` | 1 s | Lower it if a slow L2 should fall back to the loader sooner. It also bounds the heartbeat's `PING`, and a missed `PING` replaces the connection and clears L1, so keep it well above L2's latency under load |
| `heartbeat_interval` | 1 s | How fast a vanished server is noticed |
| `reconnect_min`, `reconnect_max` | 50 ms, 2 s | The backoff while L2 is down |
