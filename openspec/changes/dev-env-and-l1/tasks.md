# Tasks: development environment and L1 cache

## 1. Development environment

- [ ] 1.1 Add `scripts/dev-vm` to create the `perfcache` Colima profile (ARM64, 6 CPUs, 12 GiB), mount only this folder, set no network address, ignore all guest port forwards, and provision pinned Rust, Docker, kind, Helm, kubectl, Trivy, jq, RTK and Tokrim with `STARTER_WORKSPACE=1`
- [ ] 1.2 Create the Cargo workspace with `perfcache-core` and `perfcache`, `rust-toolchain.toml`, `Cargo.lock`, `deny.toml` and `/target` in `.gitignore`
- [ ] 1.3 Configure `quality` with `cargo fmt --check`, `cargo clippy -D warnings`, a locked strict build and `cargo test`
- [ ] 1.4 Verify the mount, network and host-refusal scenarios and record the commands in the README

## 2. Eviction policy

- [ ] 2.1 Count-min sketch with doorkeeper and halving, with unit tests
- [ ] 2.2 W-TinyLFU policy (window LRU, segmented main, admission), with property tests against a reference model

## 3. L1 cache

- [ ] 3.1 Sharded store with byte weights, lossy read buffers and an injectable clock
- [ ] 3.2 TTL expiry
- [ ] 3.3 `get_or_load` with one load per key and error delivery to every waiter
- [ ] 3.4 Stale-while-revalidate
- [ ] 3.5 Micro-benchmarks for hit latency against `moka`

## 4. Documentation

- [ ] 4.1 Replace the README setup notes with tested VM instructions, the focused test command and an L1 usage example

## Evidence

- BLOCKED | Clean checkout passes checks in the development VM | not run | not implemented yet
- BLOCKED | Checks refuse to run on the host | not run | not implemented yet
- BLOCKED | Only the project folder is visible in the VM | not run | not implemented yet
- BLOCKED | VM services are not exposed | not run | not implemented yet
- BLOCKED | Capacity is never exceeded | not run | not implemented yet
- BLOCKED | Hot keys survive a one-time scan | not run | not implemented yet
- BLOCKED | Expired entry is not served | not run | not implemented yet
- BLOCKED | Concurrent misses trigger one load | not run | not implemented yet
- BLOCKED | Loader failure reaches every waiter | not run | not implemented yet
- BLOCKED | Stale value is served during refresh | not run | not implemented yet
