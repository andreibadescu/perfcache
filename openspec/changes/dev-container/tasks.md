# Tasks: development container and lab VM

## 1. Development container

- [x] 1.1 Add `devenv/Dockerfile` on the pinned Ubuntu noble digest with build tools, python3, the `scripts/tools.lock` binaries except kind, the pinned toolchain with rustfmt and clippy, a non-root default user and `STARTER_WORKSPACE=1`
- [x] 1.2 Rewrite `scripts/dev-vm`: mount only the checkout (writable) and the preferences folder (read-only), install nothing in the VM, build the image in `up` when its inputs change, and run `run` and `shell` in a `--rm` container with the VM user, `--cap-drop ALL`, `no-new-privileges`, a read-only root, tmpfs `/tmp`, `.git` and preferences read-only and caches under `target/`
- [x] 1.3 Refuse a `.git` pointer or an unmounted preferences file before starting a container
- [x] 1.4 Replace the old `perfcache` VM with one created by the new script, after the owner's approval
- [x] 1.5 Verify the five container scenarios

## 2. Lab VM

- [x] 2.1 Add `scripts/lab run REV CMD...` and `scripts/lab delete`: refuse unknown or unreachable revisions, create `perfcache-lab` with `--mount none`, no network address and no port forwarding, ship HEAD as a Git bundle, provision from REV, run in a fresh clean clone, copy `.artifacts/` back and delete the VM unless `LAB_KEEP=1`
- [x] 2.2 Adapt `scripts/vm-provision` to provision the lab VM from the commit under test
- [x] 2.3 Verify the four lab scenarios and the network scenario for the container and both VMs

## 3. Documentation

- [x] 3.1 Update the README environment, Develop and Run sections, the v1 change list, the `scripts/bench` usage line and the benchmarks and delivery designs that place Docker work in the development VM

## Repairs

- [x] R1 Refuse a lab VM that scripts/lab did not create or that has shared folders, refuse linked `.artifacts` folders before extracting lab output, remove private addresses from the evidence, and stop Lima from forwarding guest loopback ports by moving both VMs to their own Colima home with a Lima override

## Evidence

- PASS | Clean checkout passes checks in the development container | scripts/dev-vm run: git clone of da73161 into .artifacts/clean-da73161 (no target folder), then ./check | exit 0; fmt, clippy, strict build, cargo deny clean, no warnings, 18 test suites with 108 tests ok; OpenSpec CLI unavailable, reported by ./check
- PASS | Container cannot change Git metadata or the preferences | scripts/dev-vm run at da73161 in the recreated VM: write .git/probe and .git/hooks/x, append to /run/project-starter/PREFERENCES.md, git commit --allow-empty; then find .git -newer a marker on the host | every write failed with "Read-only file system", the commit with "Unable to create .../.git/index.lock: Read-only file system"; 0 files in .git changed; the only hook, pre-commit, predates the first development VM
- PASS | Container runs without privileges | scripts/dev-vm run at da73161: id, /proc/self/status, docker socket path, ls of the host home path, SSH_AUTH_SOCK, a write probe in every mount point and in /, /etc, /usr, /opt, /var, /run | uid 501; CapEff and CapBnd 0 (CapInh, CapPrm, CapAmb also 0 at cc4584c); NoNewPrivs 1; no docker socket or CLI, no sudo; the host home shows only the path to the checkout; SSH_AUTH_SOCK unset; writable only the checkout and the per-container tmpfs /tmp, /dev/shm and /dev/mqueue
- PASS | Missing protective mount is refused | scripts/dev-vm run touch started from a clone made with --separate-git-dir, and from a clone whose starter.preferencesFile names a folder the VM does not mount | both exit 2 with "is not a directory. The container cannot protect it. Use a VM-local clone instead." and "not visible in the VM ... or use a VM-local clone."; no started file in either clone
- PASS | Checks refuse to run on the host or directly in the VM | ./check on the macOS host; limactl shell colima-perfcache (COLIMA_HOME ~/.colima-perfcache) running ./check in the checkout | both exit 2 with "Missing STARTER_WORKSPACE=1" and no cargo output; the VM has no cargo, rustc or trivy (checked at cc4584c)
- PASS | Lab VM shares nothing with the host | scripts/lab run da73161 with findmnt for virtiofs, 9p, sshfs, nfs, cifs and smb3, the list of filesystem types, ls /Users and SSH_AUTH_SOCK | no shared-folder mount; types are local only (ext4, vfat, the iso9660 cloud-init disk, kernel filesystems); /Users absent; SSH_AUTH_SOCK unset
- PASS | Lab run uses exactly the named commit | LAB_KEEP=1 scripts/lab run da73161 ./check, then scripts/lab run f338868 ./flow l2-server-and-coherence ready f338868 security in the kept VM, then scripts/lab status | clones at da73161a7eea97b50e78f2eb4aeafacba37ca5ce and f338868ea9d5b48cfbecba117f7457c46a44fa18, both clean; ./check passed with 108 tests in 18 suites and ./flow passed; exit 0 both; artifacts in .artifacts/lab/; the second run reused the kept VM and deleted it with its data; only perfcache remains
- PASS | Unknown or unreachable commit is refused | with no lab VM: scripts/lab run deadbeef1234 true; scripts/lab run 9253b84 (a dangling commit from git commit-tree, on no branch) true; scripts/lab status | exit 2 with "Unknown revision: deadbeef1234" and "is not reachable from HEAD."; no perfcache-lab profile afterwards
- PASS | Failed lab command still removes the VM | scripts/lab run da73161 with a command that ends with exit 7, then scripts/lab status | scripts/lab exit 7; artifacts copied; perfcache-lab deleted with its data
- PASS | VM services are not exposed | at da73161: python3 http.server on 0.0.0.0 in the container, on 0.0.0.0 and on 127.0.0.1 in the perfcache VM and in the lab VM; curl from the host to 127.0.0.1, the host's LAN address and each guest's own address | HTTP 200 inside each; from the host 127.0.0.1 and the LAN address refused (curl 7) for all five servers, the guest addresses timed out (curl 28); no host listener on those ports and no forwards in the dev VM's Lima log
- PASS | R1 | independent final review of a2107f8 (blockers B1 stale lab profile trusted, B2 lab output extracted through a linked folder, B3 private addresses in evidence) plus a loopback forwarding gap found while checking the final runs (a server on 127.0.0.1 in the dev VM answered on the host's 127.0.0.1 under Lima 2.3 despite --port-forwarder none). At da73161: a hand-made perfcache-lab profile with a shared folder; a fixture clone with .artifacts and then .artifacts/lab linked to /tmp/b2-target; grep for private addresses in this change; loopback servers as above | the foreign profile was refused with exit 2, the command did not run (nothing written to the share) and the VM was left in place; both linked folders refused with exit 2 before any VM, /tmp/b2-target stayed empty; the evidence names no addresses; loopback servers in both VMs unreachable from the host, Lima forwarding off through the override in ~/.colima-perfcache; a kept lab VM made by scripts/lab is still reused
