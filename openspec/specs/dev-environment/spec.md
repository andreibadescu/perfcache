# dev-environment Specification

## Purpose

Where perfcache is built, tested and benchmarked: an unprivileged development container that cannot change Git metadata or the owner's preferences, a share-free lab VM for Docker work, no exposed ports, and checks that validate every OpenSpec change.

## Requirements

### Requirement: Limited network exposure

Neither the development VM nor the lab VM SHALL have an address reachable from the
local network, and neither SHALL forward ports to the host unless its script lists
them. Both lists start empty.

#### Scenario: VM services are not exposed

- **WHEN** a test server listens on an unlisted port on all interfaces in the development container, and on all interfaces and on loopback in the development VM and in the lab VM
- **THEN** connecting from the host to that port on localhost and on the host's LAN address fails

### Requirement: Unprivileged development container

Builds, lint, tests and scans during development SHALL run in a non-root container
in the `perfcache` Colima VM with all capabilities dropped and no new privileges.
Only the checkout SHALL be writable from the container. Its `.git` directory and
the owner's preferences SHALL be mounted read-only, with no home folder, no Docker
socket and no other persistent writable path. The VM itself SHALL hold no build tools.

#### Scenario: Clean checkout passes checks in the development container

- **WHEN** the committed tree is cloned into an empty folder inside the container and `./check` runs there
- **THEN** formatting, lint, build and tests pass with no warnings

#### Scenario: Container cannot change Git metadata or the preferences

- **WHEN** a process in the container tries to create a file in `.git`, to commit, and to write the preferences file
- **THEN** each attempt fails with a read-only file system error
- **AND** `.git` on the host is unchanged

#### Scenario: Container runs without privileges

- **WHEN** the container reports its user, capabilities, privilege flag and writable paths
- **THEN** the user is not root, the effective and bounding capability sets are empty and `NoNewPrivs` is 1
- **AND** there is no Docker socket and no host home folder, and the checkout is the only writable path that outlives the container

#### Scenario: Missing protective mount is refused

- **WHEN** `scripts/dev-vm run` starts from a checkout whose `.git` is a pointer file, or whose configured preferences file is not visible in the VM
- **THEN** it exits non-zero, names the VM-local clone as the alternative and starts no container

#### Scenario: Checks refuse to run on the host or directly in the VM

- **WHEN** `./check` runs on the macOS host, and directly in the `perfcache` VM outside the container
- **THEN** both exit non-zero with the message about the missing `STARTER_WORKSPACE=1` and run no project commands

### Requirement: Share-free lab VM

Docker benchmarks, image builds, kind and other privileged tests SHALL run in a
separate, disposable Colima VM with no shared folders, on a fresh clone of one
named commit. The VM SHALL be deleted when the run ends unless the user asks to
keep it.

#### Scenario: Lab VM shares nothing with the host

- **WHEN** a command in the lab VM lists its mounts and looks for host paths and an SSH agent
- **THEN** there is no virtiofs, 9p or sshfs mount, no `/Users` folder and no `SSH_AUTH_SOCK`

#### Scenario: Lab run uses exactly the named commit

- **WHEN** `scripts/lab run REV ./check` runs for a commit reachable from HEAD
- **THEN** the command runs in a clean clone whose HEAD is REV's full SHA, and its exit status is returned
- **AND** the clone's `.artifacts/` is copied to the host and the lab VM no longer exists afterwards

#### Scenario: Unknown or unreachable commit is refused

- **WHEN** `scripts/lab run` gets a revision that does not exist or is not reachable from HEAD
- **THEN** it exits non-zero before creating a VM

#### Scenario: Failed lab command still removes the VM

- **WHEN** the command run by `scripts/lab run` exits non-zero
- **THEN** `scripts/lab` exits with that status and the lab VM is deleted

### Requirement: OpenSpec validation in checks

The development container and the lab VM SHALL provide the pinned OpenSpec CLI, so
that `./check` and `./flow` validate every change with `openspec validate --all
--strict`.

#### Scenario: Checks validate the changes with OpenSpec

- **WHEN** `./check`, which `./flow` also runs, runs in the development container and in the lab VM
- **THEN** each runs `openspec validate --all --strict`, which passes, and neither reports the CLI as unavailable
- **AND** `openspec --version` prints 2.4.1 and `node --version` prints v26.15.0 in both places

#### Scenario: Malformed change fails the check

- **WHEN** a change in a disposable clone has a requirement without a scenario
- **THEN** `./check` exits non-zero and OpenSpec names the problem

### Requirement: One lab run at a time

`scripts/lab run` SHALL refuse to start while another run holds the lab lock, and
SHALL release the lock when it ends.

#### Scenario: Second lab run is refused

- **WHEN** `scripts/lab run` starts while another lab run is in progress
- **THEN** it exits 2 naming the lock, and the first run finishes normally

#### Scenario: Lock is released after a run

- **WHEN** a lab run ends, successfully or not
- **THEN** the lock folder no longer exists and the next run starts

### Requirement: Strict lints in checks

`./check` SHALL enforce the workspace's strict rustc and Clippy lint set and the
project's rustfmt settings on every crate, with exceptions only as local
`#[expect]` attributes that state a reason.

#### Scenario: Strict lints pass

- **WHEN** `./check` runs in the development container
- **THEN** formatting, the strict lint set, the build and all tests pass with no warnings

#### Scenario: A strict lint violation fails the check

- **WHEN** a disposable clone adds `unwrap()` to library code
- **THEN** `./check` fails and names `clippy::unwrap_used`
