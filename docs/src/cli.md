# Command line

`perfcache` runs the server and talks to a running one. The development
container publishes no ports, so run both in one container:

```sh
scripts/dev-vm shell
cargo build --locked --release -p perfcache-cli
target/release/perfcache server --memory-limit 512Mi 2>/tmp/server.log &
target/release/perfcache ping --wait 10s >/dev/null
target/release/perfcache set greeting hello --ttl 10m
target/release/perfcache get greeting; echo
target/release/perfcache ping
target/release/perfcache stats
```

```text
1
hello
reply from 127.0.0.1:7470 in 0.058 ms
perfcache_connections 0
perfcache_connections_total 4
perfcache_requests_total{op="get"} 1
perfcache_requests_total{op="set"} 1
...
perfcache_memory_bytes 49593
perfcache_memory_limit_bytes 536870912
perfcache_entries 1
...
```

| Command | Effect |
| --- | --- |
| `perfcache server [--setting value]...` | Run the L2 server, see [L2 server](server.md) |
| `perfcache get KEY` | Print the value byte for byte, with no newline added |
| `perfcache set KEY [VALUE] [--ttl DURATION]` | Write VALUE, or else standard input, and print the new version |
| `perfcache del KEY` | Delete the key |
| `perfcache ping [--wait DURATION]` | Print the round trip; with `--wait`, retry until the server answers or the time is up, which the last attempt can overrun by its own `--timeout` |
| `perfcache stats` | Print the server's `/metrics` without comments |
| `perfcache bench` | Run a quick load test, below |

The client commands take `--server` (`PERFCACHE_SERVER`, default
`127.0.0.1:7470`) and `--timeout` for connecting and for each reply
(`PERFCACHE_TIMEOUT`, default `1s`). `stats` reads `--http` (`PERFCACHE_HTTP`,
default the server's host on port 7471). A flag wins over its variable, `--`
ends the options so a key may start with `-`, and `perfcache COMMAND --help`
lists a command's options.

| Exit status | Meaning |
| --- | --- |
| 0 | Success |
| 1 | `get` or `del` found no such key |
| 2 | Invalid usage or setting. Nothing was sent |
| 3 | The server is unreachable, timed out or refused the request, a `bench` request failed, or standard input or output failed |

`perfcache server` exits 0 after a drain, 1 if it cannot listen and 2 for an
invalid setting.

`perfcache bench` writes every key once, then keeps `--pipeline` requests (16) in
flight on each of `--connections` connections (4) for `--duration` (5s), over
`--keys` uniformly random keys (10,000) with `--value-size`-byte values (100) and
`--reads` percent reads (90). It is closed-loop: a stalled server lowers the rate
rather than raising the latency. Use it to check a server, and
[Benchmarks](benchmarks.md) to compare caches. A failed request or a lost
connection makes it exit 3.

In the lab VM at commit c746599, with the server on CPUs 0-1 and
`perfcache bench --duration 10s` on CPUs 2-4 of the same VM:

```text
target     127.0.0.1:7470
load       4 connections with 16 requests in flight each for 10s, 10000 keys, 100-byte values, 90% reads
requests   13219920 in 10.00 s, 1321978/s, 0 failed
read hits  100.00%
latency    p50 46.7 µs, p99 81.0 µs, p999 130.9 µs, max 1623.0 µs
(closed loop: a stalled server lowers the rate rather than raising the latency)
```
