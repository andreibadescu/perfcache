# Tasks: development environment and L1 cache

## 1. Development environment

- [x] 1.1 Add `scripts/dev-vm` to create the `perfcache` Colima profile (ARM64, 6 CPUs, 12 GiB), mount only this folder, set no network address, ignore all guest port forwards, and provision pinned Rust, Docker, kind, Helm, kubectl, Trivy, jq, RTK and Tokrim with `STARTER_WORKSPACE=1`
- [x] 1.2 Create the Cargo workspace with `perfcache-core` and `perfcache`, `rust-toolchain.toml`, `Cargo.lock`, `deny.toml` and `/target` in `.gitignore`
- [x] 1.3 Configure `quality` with `cargo fmt --check`, `cargo clippy -D warnings`, a locked strict build and `cargo test`
- [x] 1.4 Verify the mount, network and host-refusal scenarios and record the commands in the README

## 2. Eviction policy

- [x] 2.1 Count-min sketch with doorkeeper and halving, with unit tests
- [x] 2.2 W-TinyLFU policy (window LRU, segmented main, admission), with property tests against a reference model

## 3. L1 cache

- [x] 3.1 Sharded store with byte weights, lossy read buffers and an injectable clock
- [x] 3.2 TTL expiry
- [x] 3.3 `get_or_load` with one load per key and error delivery to every waiter
- [x] 3.4 Stale-while-revalidate
- [x] 3.5 Micro-benchmarks for hit latency against `moka`

## 4. Documentation

- [x] 4.1 Replace the README setup notes with tested VM instructions, the focused test command and an L1 usage example

## Repairs

- [x] R1 Re-verify the clean checkout at the final candidate, which adds the L1 code and its dependencies

## Evidence

- PASS | Clean checkout passes checks in the development VM | git clone of f9b4ee6 into /tmp/clean-c12 in the VM, then ./check | exit 0; fmt, clippy, build, cargo fetch and cargo deny clean, no warnings, 10 test suites with 57 tests ok
- PASS | Checks refuse to run on the host | ./check on the macOS host | exit 2 with "Missing STARTER_WORKSPACE=1", no cargo output
- PASS | Only the project folder is visible in the VM | findmnt, find /Users -maxdepth 3, test -e for host .ssh, .docker, .colima, Library, SSH_AUTH_SOCK | one virtiofs mount, the project folder, host paths absent, SSH_AUTH_SOCK unset, ~/.ssh has only authorized_keys
- PASS | VM services are not exposed | python3 http.server on 0.0.0.0:18080 in the VM, curl from the host | HTTP 200 inside; host to 127.0.0.1 and to the host's LAN address refused (curl 7), the guest's own address timed out (curl 28)
- PASS | Capacity is never exceeded | scripts/dev-vm run cargo test -p perfcache --test eviction capacity_is_never_exceeded (debug and --release) | 16 writers wrote 10 x 1 MiB with varying value sizes while 4 readers and a sampler ran; every sample <= 1048576, final 1044988; all 2607 present keys held their last written value and matched entry_count
- PASS | Hot keys survive a one-time scan | scripts/dev-vm run cargo test -p perfcache --test eviction hot_keys_survive_a_one_time_scan | capacity of 2,000 entries, 8 shards; 1,000 hot keys read 100 times then 1,000,000 cold keys read once; 984 of 1000 hot keys kept. Fails with 0 kept if reads never reach the policy
- PASS | Expired entry is not served | scripts/dev-vm run cargo test -p perfcache --test expiry | ManualClock: 50 ms TTL entry served at 49 ms; at 60 ms get returns None, entry_count 0 and weighted size 0. Fails if the read does not remove the entry
- PASS | Concurrent misses trigger one load | scripts/dev-vm run cargo test -p perfcache --test load concurrent_misses_trigger_one_load, repeated 30 times | 1,000 tasks on a 4-thread runtime, loader sleeps 20 ms: loader count 1, all 1,000 received its value, value cached. Without joining in-flight loads the test fails
- PASS | Loader failure reaches every waiter | scripts/dev-vm run cargo test -p perfcache --test load loader_failure_reaches_every_waiter, repeated 30 times | 100 tasks wait on a loader held at a gate, then it fails: loader count 1, all 100 got "source down", entry_count 0; the next call ran the loader again (count 2) and cached its value
- PASS | Stale value is served during refresh | scripts/dev-vm run cargo test -p perfcache --test refresh stale_value_is_served_during_refresh, repeated 20 times | ManualClock past refresh time; 100 tasks finished with "old" while the loader was still held at a gate; after release (plus 20 ms) the cache held "new" and the loader count was 1. Refreshing on every stale read gives 100 loads and fails
- PASS | R1 | self-review found the clean-checkout row recorded 84b2c7a, before any L1 code or dependency; recloned f9b4ee6 in the VM and ran ./check | exit 0 from an empty target directory, crates fetched on first build; row above updated
