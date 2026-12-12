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

It ships as a container image and a Helm chart, with Prometheus metrics and a
Grafana dashboard. The audience is hiring managers for DevOps roles, so the
method, the reproducibility and the operations matter as much as the numbers.

v1 is planned as four OpenSpec changes, built in this order:

1. [dev-env-and-l1](openspec/changes/dev-env-and-l1/proposal.md): development VM and L1 cache.
2. [l2-server-and-coherence](openspec/changes/l2-server-and-coherence/proposal.md): L2 server and invalidation.
3. [benchmarks](openspec/changes/benchmarks/proposal.md): comparisons with Redis, Valkey and Dragonfly.
4. [delivery](openspec/changes/delivery/proposal.md): image, Helm chart, monitoring and CI.

### Not in v1

- Redis compatibility. perfcache has its own protocol, client and tools.
- Sharding (v2), replicas with automatic failover (v3).
- Persistence and warm restart (v2).
- A sidecar and bindings for Python, Go and Node over a C interface (v2).
- Authentication, TLS, multi-tenancy, quotas and an admin UI.

### Assumptions

- Development, tests and benchmarks run locally in a dedicated ARM64 Colima VM.
  Numbers compare systems on the same machine. They are not absolute figures.
  Runs on other hardware (AMD64, Intel, Apple) come later.
- A few milliseconds of staleness after a write is acceptable. TTLs cap the worst case.
- Losing the cache loses no data. Applications can always reload from their source.

## Development VM

Everything runs in a dedicated Colima VM, `perfcache` (ARM64, 6 CPUs, 12 GiB,
60 GiB disk). The host only drives Colima, and commits and signs. Colima must be
installed on the host. The VM leaves the `default` profile and the host Docker
context alone.

| Command | Effect |
| --- | --- |
| `scripts/dev-vm up` | Create or start the VM, then provision it. Safe to rerun |
| `scripts/dev-vm run ./check` | Run a command in the project folder inside the VM |
| `scripts/dev-vm shell` | Open a login shell in the project folder |
| `scripts/dev-vm stop` | Stop the VM |

Provisioning installs the tools pinned with SHA-256 in `scripts/tools.lock`,
plus Rust through rustup. `rust-toolchain.toml` selects the toolchain, which
installs on first use. `/etc/profile.d/perfcache.sh` sets `STARTER_WORKSPACE=1`.

Isolation, and how to check it:

- Only this folder is mounted:
  `scripts/dev-vm run findmnt -rn -o TARGET,FSTYPE -t virtiofs` prints one line.
- No SSH agent and no host home: `scripts/dev-vm run sh -c 'echo ${SSH_AUTH_SOCK:-unset}; ls /Users/*'`.
- No network address and no port forwarding. A server listening on all interfaces
  in the VM is unreachable from the host on `127.0.0.1`, on the host's LAN address
  and on the guest's address. Outbound access stays on for downloads.
- `./check` on the host stops with `Missing STARTER_WORKSPACE=1`.

Colima still forwards the VM's own Docker socket to
`~/.colima/perfcache/docker.sock` on the host. Nothing on the host needs it.

## Develop

When building, replace Discovery with the goal, exclusions and assumptions.
Replace these setup notes with tested instructions, a demo, formatting and a
focused test command. Keep the stack small. Pin tools and lock dependencies.

1. Provision a reusable non-root dev container or VM with Git and the agent's
   tools. Limit mounts, resources and network. Keep home, credentials and Docker
   socket out. Use a disposable VM for untrusted or privileged work.
2. The default `runner=workspace` in check requires `STARTER_WORKSPACE=1` from
   guest provisioning only. For disposable offline checks, set runner to a
   preloaded `name@sha256:digest` with sh, tar and dependencies. Document any
   necessary `runner=native` exception.
3. Configure quality for strict compilation, types or schemas, warning-free lint,
   check-only formatting and behavior tests. Respect EditorConfig. Explain exceptions.

## Verify

Finish with one full check per revision. Security includes normal checks and
image includes security. For planned work use `./flow NAME ready REVIEWED_SHA`
with the same optional security or image arguments.

| When | Command |
| --- | --- |
| Formatting and lint during development | `./check style` |
| Ordinary change | `./check` |
| Dependencies, infrastructure or non-container releases | `./check security` |
| Each final container archive | `./check image /path/to/image.tar` |
| Independent inventory reassessment | `./check sbom /path/to/inventory.cdx.json` |

Scans require Trivy. Image checks also use jq. Keep the inventory with the release.

Demonstrate a useful result from a clean checkout and check one realistic failure.

## Release

Test setup and build from a clean checkout of the reviewed commit. Exclude Git
and private inputs from Docker builds. Record commit, target, archive hash, SBOM
and registry digest per image. Review permissions, migrations and rollback.
Preview first. After authorized deployment, test health and the main journey.
