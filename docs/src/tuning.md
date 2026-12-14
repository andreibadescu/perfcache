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

The throughput differences are run-to-run noise. What does trade latency against
memory is how much memory each tier gets and how much each connection may hold,
and those depend on the deployment, so this page explains them instead.

## Server settings

| Setting | Default | Change it when |
| --- | --- | --- |
| `--memory-limit` | `256Mi` | Always: set it to the memory you give the cache, sized as below. Hit rate grows with it until the working set fits |
| `--max-value-size` | `1Mi` | Values are larger. Raise `--max-frame` with it: a frame must hold the value, a 64 KiB key and 20 bytes |
| `--max-frame` | `8Mi` | You run many connections: each may hold up to this much while a request arrives, so `2Mi` halves the worst case with the default value limit |
| `--max-connections` | `1024` | You have more application instances. Each two-tier `Client` keeps one connection, and the CLI one per command. Leave headroom for restarts |
| `--handshake-timeout` | `10s` | Rarely. It frees slots held by connections that never speak |
| `--invalidation-queue` | `10000` | Clients get resets (`perfcache_resets_sent_total` rises) during write bursts while they are healthy. A larger queue absorbs bursts; a reset clears the client's whole L1 |
| `--drain-timeout` | `10s` | Keep it below the time your orchestrator waits after SIGTERM, such as Kubernetes' `terminationGracePeriodSeconds` (30 s by default) |
| `--shards` | `64` | Leave it: see above |
| `--log-format` | `text` | Use `json` where a log collector parses the lines; see [Observability](observability.md) |
| `--listen` | `0.0.0.0:7470` | Bind to a private address. There is no authentication: see the [trust model](server.md#trust-model) |
| `--http-listen` | `0.0.0.0:7471` | Bind health and metrics where your probes and Prometheus reach them |

The server starts one worker thread per CPU it may use, and it honours a
container's CPU quota. On two CPUs it served the benchmark's 30,000 requests/s
and about 1.4 M requests/s closed-loop from `perfcache bench`.

## Sizing a deployment

Start from the working set: the bytes of keys and values you want cached, plus
about 200 bytes of bookkeeping per entry (10,000 entries of 100-byte values
accounted 3.0 MB in the lab). Set `--memory-limit` to that, or to
what you can afford. Then add the connections:

- **Typical:** an idle connection holds about 14 KiB (measured with 200
  subscribed connections). Count 32 KiB each.
- **Worst case:** `max-frame + max-value-size + max(1 MiB, max-value-size +
  64 KiB) + 2 MiB + 256 KiB` per connection, about 12.3 MiB at the defaults,
  reached only by clients that send large frames and stop reading.

Allow 20% for the allocator on top of the entries. For example, with a 1 GiB
working set and 200 application connections at the default limits:

| | Memory |
| --- | --- |
| `--memory-limit` | 1 GiB |
| Typical use: 1 GiB × 1.2 + 200 × 32 KiB | about 1.21 GiB |
| Worst case: 1 GiB × 1.2 + 200 × 12.3125 MiB | about 3.60 GiB |
| Worst case with `--max-frame 2Mi`: 1 GiB × 1.2 + 200 × 6.3125 MiB | about 2.43 GiB |

Request the typical figure and limit at the worst case, or lower `--max-frame`
until the worst case is a limit you accept. A container over its limit is killed
and every client clears its L1 when it reconnects.

## Client settings

`ClientConfig` in each application:

| Field | Default | Guidance |
| --- | --- | --- |
| `l1_capacity` | 64 MiB | The latency trade-off. A read L1 answers costs under a microsecond (334 ns at p50 in the L1 benchmark); an L2 read is a network round trip, tens of microseconds (Redis's p50 was 57 µs in the same benchmark). Size L1 to the hot keys. A larger L1 repeats more of what L2 holds: in the benchmark, giving each of 4 L1 caches 1/8 of the total budget instead of 1/32 cost about 2.5 points of hit rate at the same total |
| `time_to_live` | 5 min | The worst-case staleness if an invalidation is lost, for example across a reconnect race. Shorter means fresher and more L2 reads |
| `refresh_after` | none | Set it below `time_to_live` for keys read often, so `get_or_load` refreshes them in the background instead of making a caller wait at expiry |
| `request_timeout` | 1 s | Lower it if a slow L2 should fall back to the loader sooner |
| `heartbeat_interval` | 1 s | How fast a vanished server is noticed |
| `reconnect_min`, `reconnect_max` | 50 ms, 2 s | The backoff while L2 is down |
