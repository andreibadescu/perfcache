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

- [ ] R1 Refuse a lab VM that scripts/lab did not create or that has shared folders, refuse linked `.artifacts` folders before extracting lab output, remove private addresses from the evidence, and stop Lima from forwarding guest loopback ports by moving both VMs to their own Colima home with a Lima override

## Evidence

- PASS | Clean checkout passes checks in the development container | scripts/dev-vm run: git clone of cc4584c into .artifacts/clean-cc4584c (no target folder), then ./check | exit 0; fmt, clippy, strict build, cargo deny clean, no warnings, 18 test suites with 106 tests ok; OpenSpec CLI unavailable, reported by ./check
- PASS | Container cannot change Git metadata or the preferences | scripts/dev-vm run: touch .git/probe, git commit --allow-empty, git config --local, write .git/hooks/pre-commit, append to /run/project-starter/PREFERENCES.md; then find .git -newer a marker on the host | every write failed with "Read-only file system" (rc 1, 128, 255, 2, 2); preferences readable; a checkout write succeeded; 0 files in .git changed, HEAD still cc4584c
- PASS | Container runs without privileges | scripts/dev-vm run: id, /proc/self/status, sudo and su, docker socket paths, ls /Users, /proc/self/mounts, a write probe in every mount point and in /, /etc, /usr, /opt, /var, /root, /home, /run | uid 501; CapInh, CapPrm, CapEff, CapBnd and CapAmb all 0; NoNewPrivs 1; Seccomp 2; no sudo, su authentication failure; no docker socket or CLI; /Users holds only the path to the checkout; SSH_AUTH_SOCK unset; root overlay ro, checkout rw, .git and preferences ro; writable only the checkout and the per-container tmpfs /tmp, /dev/shm and /dev/mqueue
- PASS | Missing protective mount is refused | scripts/dev-vm run touch started from a clone made with --separate-git-dir, and from a clone whose starter.preferencesFile names a folder the VM does not mount | both exit 2 with "is not a directory. The container cannot protect it. Use a VM-local clone instead." and "not visible in the VM ... or use a VM-local clone."; no started file in either clone
- PASS | Checks refuse to run on the host or directly in the VM | ./check on the macOS host; limactl shell colima-perfcache running ./check in the checkout | both exit 2 with "Missing STARTER_WORKSPACE=1" and no cargo output; the VM has no cargo, rustc or trivy and STARTER_WORKSPACE unset
- PASS | Lab VM shares nothing with the host | scripts/lab run cc4584c with findmnt for virtiofs, 9p, sshfs, nfs, cifs and smb3, the list of filesystem types, ls /Users and SSH_AUTH_SOCK | no shared-folder mount; types are local only (ext4, vfat, the iso9660 cloud-init disk, kernel filesystems); /Users absent; SSH_AUTH_SOCK unset
- PASS | Lab run uses exactly the named commit | scripts/lab run cc4584c ./check from a host with no lab VM, then colima list | clone at cc4584c76092afdfaa80df13fa9717813cb6fb7f, clean; ./check passed with 106 tests in 18 suites; exit 0; artifacts in .artifacts/lab/cc4584c76092-20261213T010011Z; perfcache-lab deleted with its data, colima list shows only default and perfcache
- PASS | Unknown or unreachable commit is refused | with no lab VM: scripts/lab run deadbeef1234 true; scripts/lab run 9253b84 (a dangling commit from git commit-tree, on no branch) true; colima list before and after | exit 2 with "Unknown revision: deadbeef1234" and "is not reachable from HEAD."; no perfcache-lab profile before or after
- PASS | Failed lab command still removes the VM | scripts/lab run cc4584c with a command that ends with exit 7, then colima list | scripts/lab exit 7; artifacts copied; perfcache-lab deleted with its data
- PASS | VM services are not exposed | python3 http.server on 0.0.0.0 in the container (18080), in the perfcache VM (18081) and in the lab VM (18082); curl from the host to 127.0.0.1, the host's LAN address and each guest's own address | HTTP 200 inside each; from the host 127.0.0.1 and the LAN address refused (curl 7) for all three, the guest addresses timed out (curl 28)
