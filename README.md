# perfcache

## Goal

perfcache is a two-tier cache written in Rust. Each application instance holds a
small in-process cache (L1) that answers reads in nanoseconds. A shared cache
server (L2) sits behind it and pushes invalidations, so a write on one instance
removes stale copies from every other instance within milliseconds.

v1 must prove three results with a benchmark anyone can rerun, against Redis,
Valkey and Dragonfly on the same machine:

1. Read latency (p50, p99, p999) for a skewed workload where a few keys get most reads.
2. Calls avoided to the backing data source when hot keys expire (stampede protection).
3. Hit rate per megabyte of cache memory.

v1 is the tool itself: the L1 cache library, the L2 server with health checks
and Prometheus metrics, the two-tier client and the benchmark harness, all
described below. Plans, specs and evidence for each step are in `openspec/`.

### Not in v1

- Packaging and operations: a container image, a Helm chart, a metrics and
  dashboard stack, and CI. They come when perfcache is distributed.

- Redis compatibility. perfcache has its own protocol, client and tools.
- Sharding (v2), replicas with automatic failover (v3).
- Persistence and warm restart (v2).
- A sidecar and bindings for Python, Go and Node over a C interface (v2).
- Authentication, TLS, multi-tenancy, quotas and an admin UI.

### Assumptions

- Development, tests and benchmarks run locally in ARM64 Colima VMs on one Mac.
  Numbers compare systems on the same machine. They are not absolute figures.
  Runs on other hardware (AMD64, Intel, Apple) come later.
- A few milliseconds of staleness after a write is acceptable. TTLs cap the worst case.
- Losing the cache loses no data. Applications can always reload from their source.

## Development environment

Work happens in two ARM64 Colima VMs. The host only drives Colima and Git, and
commits, signs and pushes. Colima, which brings Lima, must be installed on the
host. Both VMs live in their own Colima home, `~/.colima-perfcache`, so they leave
`~/.colima`, its `default` profile and the host Docker context alone. A Lima
override there, written by the scripts, turns off port forwarding: Colima's
`--port-forwarder none` alone still lets Lima 2.x forward guest loopback ports.

| VM | Used for | Shared with the host |
| --- | --- | --- |
| `perfcache`: 6 CPUs, 8 GiB, 60 GiB | Live edits: build, lint, tests and micro-benchmarks, each in a new unprivileged container | This folder (writable) and the folder holding the preferences file (read-only) |
| `perfcache-lab`: 6 CPUs, 10 GiB, 40 GiB, disposable | Docker benchmarks, image builds, kind and the final `./flow`, on a fresh clone of one commit | Nothing |

| Command | Effect |
| --- | --- |
| `scripts/dev-vm up` | Create or start the VM and build the development image when its inputs change. Safe to rerun |
| `scripts/dev-vm run ./check` | Run a command in a new development container in this folder |
| `scripts/dev-vm shell` | Open a shell in a new development container |
| `scripts/dev-vm stop` | Stop the VM |
| `scripts/lab run REV CMD [ARG...]` | Create the lab VM, run the command on a fresh clone of REV, copy the clone's `.artifacts/` to `.artifacts/lab/`, then delete the VM. Returns the command's exit status. `LAB_KEEP=1` keeps the VM for the next run |
| `scripts/lab delete` | Delete a kept lab VM |

The development image, built from `devenv/Dockerfile`, holds the tools pinned with
SHA-256 in `scripts/tools.lock` except kind, the toolchain from
`rust-toolchain.toml`, and the OpenSpec CLI that `./check` uses to validate
`openspec/changes/`. OpenSpec and its dependencies are pinned with integrity hashes
in `devenv/openspec/package-lock.json` and installed without package scripts. The
lab VM installs the same tools, kind included, with `scripts/vm-provision` from
the commit under test. Both set `STARTER_WORKSPACE=1`.
The `perfcache` VM itself has no tools and does not set it.

Each development container:

- runs as the VM user (uid 501), not root, with all capabilities dropped,
  `no-new-privileges` and a read-only root filesystem;
- can write this folder and nothing else on the host. `.git` is mounted read-only
  over it, and the preferences file read-only at `/run/project-starter/PREFERENCES.md`.
  `/tmp` is a tmpfs that disappears with the container. Cargo and Trivy keep their
  downloads in `target/`;
- has no host home folder, no SSH agent and no Docker socket. It has outbound
  network access and publishes no ports.

`scripts/dev-vm` refuses a checkout whose `.git` is a pointer file, or whose
configured preferences file is not visible in the VM, and names a VM-local clone
as the alternative. `scripts/lab` uses an existing `perfcache-lab` VM only if it
created it and the VM has no shared folders, and it refuses a linked `.artifacts`
folder rather than extracting lab output through it. One lab run at a time: a
second exits 2 while the first holds `~/.colima-perfcache/perfcache-lab.lock`.

Isolation, and how to check it:

- The container cannot write Git metadata and has no privileges:
  `scripts/dev-vm run sh -c 'id -u; grep -E "^(CapEff|CapBnd|NoNewPrivs)" /proc/self/status; touch .git/probe'`
  prints 501, two zero capability sets, `NoNewPrivs: 1` and `Read-only file system`.
- Nothing builds directly in the VM: `COLIMA_HOME=~/.colima-perfcache colima ssh --profile perfcache -- sh -c "cd '$PWD' && ./check"`
  stops with `Missing STARTER_WORKSPACE=1`, as `./check` does on the host.
- The lab VM shares nothing: `scripts/lab run HEAD findmnt -rn -t virtiofs,9p,fuse.sshfs`
  prints nothing.
- Neither VM has a network address or forwards ports. A server listening on all
  interfaces in the container or in either VM, or on loopback in either VM, is
  unreachable from the host on `127.0.0.1` and on the host's LAN address. Outbound
  access stays on for downloads.

Colima still forwards each VM's own Docker socket to `~/.colima-perfcache/PROFILE/docker.sock`
on the host. Nothing on the host needs it.

## Develop

One-time setup on the macOS host: install Colima, then run `scripts/dev-vm up`.
It creates the VM and builds the development image described above, and is safe
to rerun. Every command below runs in a development container through
`scripts/dev-vm run`.

| Task | Command |
| --- | --- |
| Formatting and lint | `scripts/dev-vm run ./check style` |
| Format the code | `scripts/dev-vm run cargo fmt --all` |
| All tests | `scripts/dev-vm run cargo test --locked --workspace` |
| Focused tests, for example one-load-per-key | `scripts/dev-vm run cargo test --locked -p perfcache --test load` |
| Policy property tests | `scripts/dev-vm run cargo test --locked -p perfcache-core --test policy_model` |
| Protocol property tests and fuzz target | `scripts/dev-vm run cargo test --locked -p perfcache-core --test protocol` |
| Server scenarios | `scripts/dev-vm run cargo test --locked -p perfcache-server` |
| Command and server process scenarios | `scripts/dev-vm run cargo test --locked -p perfcache-cli` |
| Coherence scenarios | `scripts/dev-vm run cargo test --locked -p perfcache --test coherence` |
| Example below | `scripts/dev-vm run cargo run --locked -p perfcache --example l1` |
| L1 hit latency against `moka` | `scripts/dev-vm run cargo bench --locked -p perfcache --bench hit_latency` |

Layout: `crates/perfcache-core` holds the W-TinyLFU policy, frequency sketch,
slot hashing and wire protocol, `crates/perfcache` the L1 cache and two-tier
client, `crates/perfcache-server` the L2 server library, `crates/perfcache-cli`
the `perfcache` command and `crates/perfcache-bench` the benchmark harness.
Plans and evidence live in `openspec/changes/`.

Lints are strict and live in the workspace `Cargo.toml`: rustc's `unsafe_code` is
forbidden, Clippy's `pedantic` and `cargo` groups are on, and selected `nursery`
and `restriction` lints (such as `unwrap_used` outside tests) are listed with
their reasons. `./check` denies every warning. An exception is a local
`#[expect(lint, reason = "...")]`, which fails once the code no longer needs it.
`rustfmt.toml` holds the formatting options.

Dependencies are locked in `Cargo.lock`. A new crate version must be at least
7 days old: `scripts/dev-vm run scripts/dep-age` checks every locked crates.io
package and runs as part of `./check security`. Pin an older release with
`cargo update -p NAME --precise VERSION`. Approved exceptions go in
`scripts/dep-age.allow` as `name version`. Tool exceptions are noted in
`scripts/tools.lock`, and npm packages for OpenSpec in `devenv/openspec/EXCEPTIONS`.

## Use the L1 cache

```rust
//! L1 cache example: 1,000 concurrent misses share one load, then reads are hits.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use perfcache::Cache;

#[tokio::main]
async fn main() {
    // At most 64 MiB of entries, refreshed in the background after 30 s, expired after 5 min.
    let cache: Cache<String, Arc<str>> = Cache::builder(64 << 20)
        .refresh_after(Duration::from_secs(30))
        .time_to_live(Duration::from_secs(300))
        .build();
    let loads = Arc::new(AtomicUsize::new(0));

    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..1_000 {
        let (cache, loads) = (cache.clone(), loads.clone());
        tasks.spawn(async move {
            let load = move |key: String| async move {
                loads.fetch_add(1, Ordering::Relaxed);
                tokio::time::sleep(Duration::from_millis(20)).await; // a slow database
                Ok::<_, std::io::Error>(Arc::from(format!("profile of {key}")))
            };
            cache.get_or_load("user:42".to_owned(), load).await
        });
    }
    let results = tasks.join_all().await;
    let ok = results.iter().filter(|r| r.is_ok()).count();
    println!(
        "{ok} callers got a value from {} load",
        loads.load(Ordering::Relaxed)
    );

    let start = Instant::now();
    let value = cache.get("user:42");
    println!("hit {value:?} in {:?}", start.elapsed());
    println!(
        "{} entry, {} of {} bytes used",
        cache.entry_count(),
        cache.memory_used(),
        cache.capacity()
    );
}
```

Expected output (the hit time varies, and the bytes used depend on the number of
shards, here 32 on 6 CPUs):

```text
1000 callers got a value from 1 load
hit Some("profile of user:42") in 2.833µs
1 entry, 25045 of 67108864 bytes used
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

### L1 hit latency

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
compare two caches on one machine and are not absolute figures. [Benchmarks](#benchmarks)
compares perfcache with Redis, Valkey and Dragonfly.

## Run the L2 server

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

## Use the command line

`perfcache` runs the server and talks to a running one. The development
container publishes no ports, so run both in one container:

```sh
scripts/dev-vm shell
cargo build --locked --release -p perfcache-cli
target/release/perfcache server --memory-limit 512Mi 2>/tmp/server.log &
until target/release/perfcache ping >/dev/null 2>&1; do sleep 0.1; done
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
| `perfcache server [--setting value]...` | Run the L2 server, as above |
| `perfcache get KEY` | Print the value byte for byte, with no newline added |
| `perfcache set KEY [VALUE] [--ttl DURATION]` | Write VALUE, or else standard input, and print the new version |
| `perfcache del KEY` | Delete the key |
| `perfcache ping` | Print the round trip |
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
[Benchmarks](#benchmarks) to compare caches. A failed request or a lost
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

## Use the two-tier client

`perfcache::Client` puts an L1 in front of the server. Writes go to L2, which
pushes `(key, version)` to every other client, and each client drops older L1
copies. Run the example against a server started as above:

```rust
//! Two clients share one L2 server: a write through one removes the other's stale copy.
//!
//! Needs a running `perfcache server` at `PERFCACHE_SERVER` (default 127.0.0.1:7470).

use std::sync::Arc;
use std::time::Duration;

use perfcache::{Client, ClientConfig};

fn text(value: Option<Arc<[u8]>>) -> String {
    value.map_or_else(
        || "nothing".to_owned(),
        |v| String::from_utf8_lossy(&v).into_owned(),
    )
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let server = std::env::var("PERFCACHE_SERVER").unwrap_or_else(|_| "127.0.0.1:7470".to_owned());
    let a = Client::start(ClientConfig::new(server.clone()));
    let b = Client::start(ClientConfig::new(server));
    for client in [&a, &b] {
        if !client.wait_connected(Duration::from_secs(2)).await {
            return Err("no perfcache server reachable at PERFCACHE_SERVER".into());
        }
    }

    a.set(b"greeting", &b"hello"[..], None).await?;
    println!(
        "B reads {} (from L2, now in B's L1)",
        text(b.get(b"greeting").await?)
    );
    println!("B reads {} (from L1)", text(b.get(b"greeting").await?));
    a.set(b"greeting", &b"bonjour"[..], None).await?;
    tokio::time::sleep(Duration::from_millis(5)).await;
    println!(
        "B reads {} after A's write",
        text(b.get(b"greeting").await?)
    );

    let load = |key: Arc<[u8]>| async move {
        Ok::<_, std::io::Error>(
            format!("profile of {}", String::from_utf8_lossy(&key)).into_bytes(),
        )
    };
    let profile = b.get_or_load(b"user:7", load).await?;
    println!(
        "B loaded {}; A now reads {}",
        text(Some(profile)),
        text(a.get(b"user:7").await?)
    );
    println!("{:?}", b.metrics());
    Ok(())
}
```

```sh
scripts/dev-vm run cargo run --locked -p perfcache --example two_tier
```

```text
B reads hello (from L2, now in B's L1)
B reads hello (from L1)
B reads bonjour after A's write
B loaded profile of user:7; A now reads profile of user:7
```

In the coherence test, a write through one client was visible to the other within
0.4 ms at p99 over 500 writes on the development VM (the target is 5 ms).

When something goes wrong:

| Event | What the client does |
| --- | --- |
| A fetch races a newer write | Returns the fetched value to its caller but does not cache it |
| The server drops this client's invalidations (slow reader) | Receives `RESET` and clears its whole L1 |
| L2 is unreachable | Serves L1 until entries expire; `get_or_load` calls the loader and caches in L1 only; `get` and `set` return `ClientError::Unavailable` |
| L2 stops answering but the socket stays open | A `PING` heartbeat (every second by default) gets no reply, so the client drops the connection and treats it as unreachable |
| L2 comes back, or restarts empty | Reconnects with backoff from 50 ms to 2 s with jitter, clears its whole L1 and counts the reconnect |
| L2 becomes reachable for the first time after the client started during an outage | Clears what it loaded meanwhile, because invalidations sent before it connected never reached it |

The worst-case staleness is the TTL, so choose `time_to_live` with that in mind.
`Client::metrics` returns L1 and L2 hits and misses, loader calls, invalidations,
resets, reconnects and whether a connection is open.

## Benchmarks

```sh
scripts/lab run HEAD scripts/bench
```

This runs on a clean clone in the lab VM. It compares perfcache with Redis 8.10.4,
Valkey 9.2.1 and Dragonfly 2.1.0 and writes `report.md` and the JSON results to
`.artifacts/lab/COMMIT-TIME/bench/TIME/`. A full run takes about 25 minutes. If
any target fails to start or errors, the report names the target and the reason,
the other targets still run, and the command exits non-zero. Containers are
removed at the end of every run.

| Variable | Effect |
| --- | --- |
| `BENCH_QUICK=1` | Short smoke run of every suite, at 512 MiB only |
| `BENCH_TARGETS`, `BENCH_SUITES`, `BENCH_LIMITS_MIB` | Narrow a run, for example `BENCH_TARGETS='perfcache redis'` |
| `BENCH_BREAK=TARGET` | Make one target fail its health check, to test failure reporting |

The report records the commit and any uncommitted changes, both read before the
build. It also records the host CPU and memory (passed by `scripts/lab`, because
the VM sees a generic CPU), the VM, Docker, the image digests and the limits.

### Method

- **Targets** run one at a time, pinned by digest, each on CPUs 0-1 with 2 GiB,
  on an internal Docker network without outbound access. The harness runs in its
  own container on CPUs 2-4, and CPU 5 is left to the VM. The CPUs are pinned with
  `cpuset`. CFS quotas (`--cpus`) stalled the load generator for 8 ms whenever a
  quota ran out.
- **perfcache** runs as 4 application instances in the harness, each with its own
  L1, sharing one L2 server container. Redis, Valkey and Dragonfly are driven by a
  small pipelined RESP client.
- **Latency:** open loop at 30,000 requests/s for 10 s, Zipf s = 0.99 over
  1,000,000 keys, values of 100 to 1,000 bytes, 95% reads. Latency runs from each
  request's scheduled start, so queueing delay counts. perfcache reads that hit an
  L1 are answered on the generator thread, as an application reads its cache
  (each L1 holds 32 MiB here). Every request that needs the network, for every
  target, starts as a Tokio task, and the report measures that harness floor. The
  generator keeps a CPU to itself. Each run is repeated 5 times; the table shows
  the median and the range of p99.
- **Stampede:** 1,000 readers read one hot key from 100 ms before its 1 s TTL ends
  until 500 ms after, against a simulated data source that takes 2 ms per load.
  perfcache uses `get_or_load`, the others plain cache-aside. Repeated 5 times.
- **Hit rate per MB:** a Zipf trace of 8,000,000 requests over 16,000,000 keys,
  after 4,000,000 warm-up requests, replayed with cache-aside at 512 MiB and 1 GiB.
  It touches about 2 million keys, about 2 GiB of data, so every target evicts. The
  report shows the trace's ceiling (every key's first read misses) and marks a
  target that did not fill its limit. Every target gets the same total budget, so
  perfcache's near caches get no free memory: each of its 4 L1 caches gets 1/32
  of it (`BENCH_L1_SHARE`) and its L2 the remaining 88%. A write a full target
  refuses with an out-of-memory error counts as not stored.

### Results

From one reviewed full run at commit 9f0c50a on 2026-12-13, on an Apple M4 Pro
with 24 GiB (lab VM with 6 CPUs and 10 GiB).

| Target | p50 µs | p99 µs | p999 µs | Data source calls per expiry | Hit rate at 512 MiB | Hit rate at 1 GiB |
| --- | --- | --- | --- | --- | --- | --- |
| perfcache | 1.5 | 102.5 | 144.3 | 4 | 75.50% | 78.76% |
| Redis | 56.6 | 96.0 | 317.4 | 1,000 | 74.81% | 79.90% |
| Valkey | 57.9 | 92.0 | 279.8 | 1,000 | 74.86% | 79.93% |
| Dragonfly | 71.9 | 141.1 | 727.6 | 1,000 | 75.81% | 80.45% |

The trace's ceiling is 81.43%: no cache can do better.

- **Latency:** every target sustained 30,000 requests/s with no errors. 59% of
  perfcache's reads were answered in process, which puts its p50 at 1.5 µs. The
  harness's own cost of starting a network request was 13 to 17 µs at p50 for every
  target, so network latencies are compared on equal terms. perfcache's p99 and
  p999 come from its L2 misses, which take a network round trip like any server's,
  and are level with Redis and Valkey.
- **Stampede:** perfcache called the data source once per application instance,
  4 times per expiry. Plain cache-aside called it once per reader, 1,000 times.
- **Hit rate per MB:** perfcache beats Redis and Valkey at 512 MiB, 75.50% against
  74.81%, and trails them at 1 GiB, 78.76% against 79.90%, while its limit bounds
  what it really allocates. Its eviction policy keeps the right keys, but each
  entry carries more bookkeeping than in Redis, and the L1 caches repeat the
  hottest keys. Dragonfly refused about 1.6 million writes at 512 MiB rather than
  evict, which acts like admission control, and reached the best hit rate at both
  limits.
- **Splitting the budget:** giving each L1 an eighth of the budget, as earlier runs
  did, cost about 2.5 points at both limits. A larger L1 answers more reads in
  process; a larger L2 holds more distinct keys. The measurement behind the 1/32
  default is in `openspec/` under the `memory-efficiency` change.

### Limits

- The numbers compare systems on one Mac, in one VM, under equal limits. They are
  not absolute figures and say nothing yet about other hardware. CI does not gate
  on wall-clock numbers.
- Network latencies include the harness's cost of starting a Tokio task, shown as
  the harness floor. In-process reads do not pay it, which is the point of a near
  cache, but they still include the generator's own timing, shown as start lag.
- Dragonfly needs at least 256 MiB per thread, 512 MiB with its 2 threads, so the
  limits are 512 MiB and 1 GiB.
- The hit-rate trace is one static Zipf distribution. Workloads whose hot set
  shifts, or with scans, favour different policies.
- perfcache's L1 and L2 split of the budget is a deployment choice. The report
  uses 1/32 per L1 for hit rate; the latency suite gives each L1 32 MiB.
- perfcache's client caches in process. The other targets are used without
  client-side caching, so every read is a network round trip. Their stampede
  numbers are for plain cache-aside. A client with a lock or single-flight would
  also avoid most calls.

## Verify

Finish with one full check per revision. Security includes normal checks and
image includes security. For planned work use `./flow NAME ready REVIEWED_SHA`
with the same optional security or image arguments, on a clean clone of the
reviewed commit: `scripts/lab run REVIEWED_SHA ./flow NAME ready REVIEWED_SHA`.

| When | Command |
| --- | --- |
| Formatting and lint during development | `./check style` |
| Ordinary change | `./check` |
| Dependencies, infrastructure or non-container releases | `./check security` |
| Each final container archive | `./check image /path/to/image.tar` |
| Independent inventory reassessment | `./check sbom /path/to/inventory.cdx.json` |

Provision Trivy in the guest. Allow database downloads or preload and refresh
the databases and disable updates for offline use. Source and image scans need GNU tar.
Image checks also need jq and sha256sum or shasum. Keep inventories with releases.

Demonstrate a useful result from a clean checkout and check one realistic failure.

## Release

Test setup and build from a clean checkout of the verified commit before archival.
Exclude Git and private inputs from Docker builds. Record commit, target, archive hash, SBOM
and registry digest per image. Review permissions, migrations and rollback.
Preview first. After authorized deployment, test health and the main journey.
