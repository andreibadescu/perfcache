# Tasks: development container and lab VM

## 1. Development container

- [ ] 1.1 Add `devenv/Dockerfile` on the pinned Ubuntu noble digest with build tools, python3, the `scripts/tools.lock` binaries except kind, the pinned toolchain with rustfmt and clippy, a non-root default user and `STARTER_WORKSPACE=1`
- [ ] 1.2 Rewrite `scripts/dev-vm`: mount only the checkout (writable) and the preferences folder (read-only), install nothing in the VM, build the image in `up` when its inputs change, and run `run` and `shell` in a `--rm` container with the VM user, `--cap-drop ALL`, `no-new-privileges`, a read-only root, tmpfs `/tmp`, `.git` and preferences read-only and caches under `target/`
- [ ] 1.3 Refuse a `.git` pointer or an unmounted preferences file before starting a container
- [ ] 1.4 Replace the old `perfcache` VM with one created by the new script, after the owner's approval
- [ ] 1.5 Verify the five container scenarios

## 2. Lab VM

- [ ] 2.1 Add `scripts/lab run REV CMD...` and `scripts/lab delete`: refuse unknown or unreachable revisions, create `perfcache-lab` with `--mount none`, no network address and no port forwarding, ship HEAD as a Git bundle, provision from REV, run in a fresh clean clone, copy `.artifacts/` back and delete the VM unless `LAB_KEEP=1`
- [ ] 2.2 Adapt `scripts/vm-provision` to provision the lab VM from the commit under test
- [ ] 2.3 Verify the four lab scenarios and the network scenario for the container and both VMs

## 3. Documentation

- [ ] 3.1 Update the README environment, Develop and Run sections, the v1 change list, the `scripts/bench` usage line and the benchmarks and delivery designs that place Docker work in the development VM

## Evidence

- BLOCKED | Clean checkout passes checks in the development container | not run | not implemented yet
- BLOCKED | Container cannot change Git metadata or the preferences | not run | not implemented yet
- BLOCKED | Container runs without privileges | not run | not implemented yet
- BLOCKED | Missing protective mount is refused | not run | not implemented yet
- BLOCKED | Checks refuse to run on the host or directly in the VM | not run | not implemented yet
- BLOCKED | Lab VM shares nothing with the host | not run | not implemented yet
- BLOCKED | Lab run uses exactly the named commit | not run | not implemented yet
- BLOCKED | Unknown or unreachable commit is refused | not run | not implemented yet
- BLOCKED | Failed lab command still removes the VM | not run | not implemented yet
- BLOCKED | VM services are not exposed | not run | not implemented yet
