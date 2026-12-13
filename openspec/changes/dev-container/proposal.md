# Development container and lab VM

Planned after `l2-server-and-coherence` and before `benchmarks` is finished. It
replaces the development environment introduced by `dev-env-and-l1`.

## Why

The owner's preferences now forbid building directly in a VM with a writable host
checkout. Until now every build, test and benchmark ran in the `perfcache` Colima
VM, which mounts the checkout writable with `.git` included. Any build script,
test or benchmark could therefore rewrite Git hooks, config or history that the
host later uses with the signing key.

## Who benefits

- The owner: code run during builds can no longer change Git metadata or the
  preferences, and privileged work (Docker, kind) has no path to host files.
- Reviewers, who can rerun checks and benchmarks from one exact commit in a VM
  that shares nothing with the host.

## What changes

- The `perfcache` VM becomes a bare container host. It mounts the checkout
  writable and the preferences folder read-only, and has no build tools of its own.
- `scripts/dev-vm run` and `shell` run in an unprivileged container built from
  `devenv/Dockerfile`: non-root, all capabilities dropped, no new privileges, a
  read-only root filesystem, only the checkout writable, `.git` and the
  preferences read-only, no home folder and no Docker socket.
- `scripts/lab` creates a separate, disposable `perfcache-lab` VM with no shared
  folders, ships one commit into it as a Git bundle, runs one command on a fresh
  clone, copies `.artifacts/` back and deletes the VM.
- The README and the benchmarks and delivery designs say where each kind of work runs.

## Observable outcome

`scripts/dev-vm run ./check` passes in the container, while writes to `.git` or
the preferences fail there and `./check` refuses to run directly in the VM.
`scripts/lab run HEAD ./check` passes in a VM with no host mounts and leaves no VM
behind.

## Out of scope

- Committing, signing and pushing, which stay on the host.
- A VM-local clone fallback for checkouts whose `.git` is a pointer file or that
  lack the read-only mounts. `scripts/dev-vm` refuses them and names the fallback.
- VM-local snapshots for untrusted dependencies. No untrusted dependency is
  planned. Crates stay locked and age-checked by `scripts/dep-age`.
- Running the benchmarks (`benchmarks`) and the kind test (`delivery`).
