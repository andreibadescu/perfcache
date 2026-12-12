# Design: development environment and L1 cache

## Workspace

One Cargo workspace with a pinned toolchain in `rust-toolchain.toml`, a committed
`Cargo.lock` and `cargo deny` for licences and advisories. This change adds two
crates. Later changes add `perfcache-server` and `perfcache-bench`.

| Crate | Role |
| --- | --- |
| `perfcache-core` | Eviction policy shared by L1 and, later, L2 |
| `perfcache` | L1 cache and `get_or_load` |

## Development VM

- A dedicated Colima profile `perfcache`: ARM64, Virtualization.framework, 6 CPUs,
  12 GiB of 24 GiB. The existing `default` profile (2 CPUs, 2 GiB) is too small for
  benchmarks and is left untouched.
- **Mounts:** only `~/p/perfcache`, writable. Colima mounts the home folder by
  default, so the script passes an explicit mount list. No SSH agent forwarding.
- **Tools:** Rust, Docker, kind, Helm, kubectl, Trivy, jq, RTK and Tokrim are
  installed inside the VM at pinned versions with checksums. `STARTER_WORKSPACE=1`
  is set there. Docker inside the VM is that VM's own daemon, so later benchmarks
  and kind need no host socket and no host tools.
- **Network:** the VM gets no address on the local network (no
  `--network-address`). Automatic port forwarding to the host is turned off with a
  Lima rule that ignores every guest port. Ports are forwarded to host localhost
  only when the script lists them, and the list starts empty. Outbound access
  stays on, because provisioning, crate downloads and image pulls need it.
  Benchmark containers in later changes use internal Docker networks with no
  outbound access.
- **Host:** commits and signing stay on the macOS host, where the signing key is.
  The host runs no builds, tests or tool installs.
- **Recovery:** the VM holds no state that is not in Git or downloadable again.
  Deleting and recreating the profile with the script restores it.

## L1 cache

- **Eviction: W-TinyLFU, implemented in `perfcache-core`.** A small window LRU
  (1% of capacity) feeds a segmented LRU main area. A count-min sketch with 4-bit
  counters, a doorkeeper filter and periodic halving estimates frequency. Per
  expected entry, rounded up to a power of two, it uses 8 bytes of counters in four
  rows and 4 bytes of doorkeeper bits, and it halves after 10 accesses per entry. A
  candidate leaving the window is admitted only if it is more frequent than the
  main area's victim. This keeps hot keys through scans, which plain LRU does not.
  Writing our own policy is the project's central engineering claim. `moka`, which
  implements a similar policy, is the reference in tests and micro-benchmarks and
  the fallback if our implementation misses its targets.
- **Concurrency.** The cache is split into shards by key hash (a power of two, at
  least 4 times the CPU count). Each shard has its own lock and policy. Reads record
  accesses in a lossy per-shard ring buffer that is drained under the lock in
  batches, so a read does not take the policy lock. The buffer has 256 slots: the
  reader that fills it pays for the drain, so with 64 slots 1.6% of reads paid and
  the single-reader p99 was 1 µs. With 256 that cost moves below the p99.
- **Weight.** Capacity is in bytes. Each entry weighs key length plus value length
  plus a fixed overhead for its table slot, policy node and sketch share. The
  overhead assumes the worst case just after the table and node list double, so the
  capacity bounds real allocations. A test checks this against allocation sizes:
  for `u64` keys and values it is 208 bytes, and the measured peak was 186.
- **Time.** All expiry uses an injectable clock so tests are deterministic. A read
  never returns an expired entry and removes it. Expired entries that are never read
  again stay until eviction pushes them out, which costs capacity but not
  correctness. A timer wheel can reclaim them earlier if benchmarks show it matters.
- **`get_or_load`.** A per-key in-flight map holds a shared future. The first caller
  runs the loader and the others await the same result. Errors are delivered to
  every waiter and never cached. Each entry has a refresh time and an expiry time.
  Between them, the first reader starts one background refresh and every reader
  gets the current value. The refresh runs on a spawned Tokio task, so loaders must
  be `Send + 'static`. If the loading caller is cancelled or panics, a guard
  releases the key and a waiter takes over the load.
- **Recovery.** L1 is never the source of truth. Losing it costs reloads from the
  application's data source, not data.

Target, not acceptance criterion: L1 hit p99 below 1 µs with 8 reader threads on the
development VM. The micro-benchmark output states whether it was met.
