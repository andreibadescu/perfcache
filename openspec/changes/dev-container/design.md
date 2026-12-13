# Design: development container and lab VM

## Where work runs

| Work | Where | Host files it can write |
| --- | --- | --- |
| Live edits, build, lint, tests, `./check`, `cargo bench` micro-benchmarks | Container in the `perfcache` VM | The checkout, except `.git` |
| Docker benchmarks (`scripts/bench`), image builds, kind, final `./flow` | `perfcache-lab` VM, fresh clone of one commit | None. `.artifacts/` is copied back by the host |
| Commit, sign, push | macOS host | Everything, as the owner |

Both VMs live in a dedicated Colima home, `~/.colima-perfcache`, set by
`scripts/colima-home`. Lima 2.x still forwards guest ports bound to loopback when
Colima is started with `--port-forwarder none`: a server on the dev VM's
127.0.0.1 answered on the host's 127.0.0.1, so guest code could take over host
loopback ports. Lima reads `_lima/_config/override.yaml` from its home, so the
scripts write one there that ignores every guest port, TCP and UDP, on every
address. A separate home keeps that override away from the owner's other Colima
profiles.

Both scripts reach the guests through `limactl shell`, the Lima command Colima
wraps, because `colima ssh` turns every non-zero exit status into 1.

## Development VM

- Colima profile `perfcache`: ARM64, `vz`, 6 CPUs, 8 GiB (down from 12, because
  the benchmarks move out), no network address, `--port-forwarder none`, no SSH agent.
- Mounts: the checkout writable and the folder holding the preferences file
  (`git config --local --get starter.preferencesFile`) read-only. Colima mounts
  folders, not files, so the whole folder is visible read-only in the VM. Only the
  file reaches the container.
- Nothing is installed in the VM and `STARTER_WORKSPACE=1` is not set there, so
  `./check` refuses to run directly in it.

## Development container

- Image `perfcache-dev:<hash>`, built in the VM's Docker from `devenv/Dockerfile`,
  `scripts/tools.lock` and `rust-toolchain.toml` only (piped as a tar context).
  The tag is the SHA-256 of those three files, so `scripts/dev-vm up` rebuilds when
  any of them changes and `run` refuses a stale image. Base: the pinned Ubuntu
  noble digest the benchmarks already use. It installs build tools, python3 for
  `scripts/dep-age`, the `tools.lock` binaries except kind (no Docker here) and
  the pinned toolchain with rustfmt and clippy, all owned by root and read-only to
  the user. `STARTER_WORKSPACE=1` is set in the image. The folder is `devenv/`,
  not `dev/`, because Trivy skips a top-level `dev` folder and `./check security`
  would never scan the Dockerfile.
- Every `run` and `shell` is a new `docker run --rm` with:
  - `--user` the VM user's uid and gid (501:1000), which own the virtiofs files;
  - `--cap-drop ALL`, `--security-opt no-new-privileges`, `--read-only`;
  - the checkout at its host path, writable; `.git` bind-mounted over it read-only;
    the preferences file read-only at `/run/project-starter/PREFERENCES.md`, the
    trusted path `AGENTS.md` names;
  - tmpfs at `/tmp` (also `HOME`), the only writable path outside the checkout,
    gone when the container exits;
  - `CARGO_HOME` and `TRIVY_CACHE_DIR` under `target/`, so downloads persist in the
    ignored build folder rather than in another writable mount;
  - `GIT_OPTIONAL_LOCKS=0`, so `git status` does not try to refresh the index;
  - the default bridge network with outbound access for crates and the Trivy
    database, and no published ports.
- Before starting a container the script refuses, with exit 2 and the VM-local
  clone named as the alternative, when `.git` is not a directory or the configured
  preferences file is not visible in the VM.
- Containers are short-lived, so an image change takes effect on the next command
  and nothing accumulates outside the checkout.

## Lab VM

- Colima profile `perfcache-lab`: ARM64, `vz`, 6 CPUs, 10 GiB, 40 GiB disk,
  `--mount none`, no network address, `--port-forwarder none`, no SSH agent.
  Outbound access stays on for packages, crates and image pulls. The benchmark
  layout (targets on CPUs 0-1, harness on 2-4) is unchanged.
- `scripts/lab run REV CMD...` resolves REV on the host and requires it to be
  reachable from HEAD, before creating anything. `git bundle` needs a ref, so the
  bundle carries HEAD and the VM checks out REV detached.
- Provisioning uses `scripts/vm-provision` and `scripts/tools.lock` taken from REV
  with `git archive`, so the lab's tools match the commit under test.
- Each run clones the bundle into a new directory, checks the clone is clean at
  REV, runs CMD there with `STARTER_WORKSPACE=1`, and streams the clone's
  `.artifacts/` back to `.artifacts/lab/<sha12>-<UTC time>/` on the host. Host
  `tar` refuses absolute paths, `..` and extraction through symlinks.
- The VM is deleted when the run ends, including after failures and interrupts.
  `LAB_KEEP=1` keeps it for inspection or for several runs in a row. A later run
  reuses a kept VM and says so. `scripts/lab delete` removes it.
- A VM is used only if it carries the marker `/etc/perfcache-lab`, written when
  `scripts/lab` creates it, and has no shared-folder mount and no `/Users`. An
  existing profile that fails this check is refused and left alone, because it may
  not be ours.
- The development container can write the checkout, so it could plant a link at
  `.artifacts` or `.artifacts/lab`. `scripts/lab` refuses linked folders there,
  before creating the VM and again before extracting, and extracts into a new folder.
- `scripts/lab run` returns CMD's exit status. Its own setup errors exit 2.

## Existing VM

The old `perfcache` VM is deleted and recreated with the new mounts, after the
owner approves. It holds nothing that is not in Git or downloadable again: its
last benchmark run ended with exit 0 at 2026-12-12 22:01 UTC and no processes or
containers remain. Its output stays on the host in `.artifacts/bench/` and is not
used. `target/` on the host is kept. The clean-checkout scenario builds from an
empty target folder anyway.

## Recovery

Neither VM holds state outside Git and downloads. Deleting either profile and
rerunning `scripts/dev-vm up` or `scripts/lab run` restores it. A lost dev
container costs nothing, because the next command starts a new one.
