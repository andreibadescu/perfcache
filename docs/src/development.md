# Development

## Environment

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
| Lint the chart and check the rendered manifest | `scripts/dev-vm run scripts/manifests` |
| Image, chart and manifest on a kind cluster | `scripts/lab run HEAD scripts/kind-test` |
| Protocol property tests and fuzz target | `scripts/dev-vm run cargo test --locked -p perfcache-core --test protocol` |
| Server scenarios | `scripts/dev-vm run cargo test --locked -p perfcache-server` |
| Command and server process scenarios | `scripts/dev-vm run cargo test --locked -p perfcache-cli` |
| Coherence scenarios | `scripts/dev-vm run cargo test --locked -p perfcache --test coherence` |
| L1 cache example | `scripts/dev-vm run cargo run --locked -p perfcache --example l1` |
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
