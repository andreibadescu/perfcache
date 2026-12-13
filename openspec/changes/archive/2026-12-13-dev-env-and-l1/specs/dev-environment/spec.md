# Development environment

## ADDED Requirements

### Requirement: Isolated development VM

All builds, tests, scans and benchmarks SHALL run in a dedicated ARM64 Colima VM
that mounts only the project folder and holds no host credentials or Docker socket.

#### Scenario: Clean checkout passes checks in the development VM

- **WHEN** a fresh clone is provisioned with the documented VM script and `./check` runs inside it
- **THEN** formatting, lint, build and tests pass with no warnings

#### Scenario: Checks refuse to run on the host

- **WHEN** `./check` runs on the macOS host
- **THEN** it exits non-zero with the message about the missing `STARTER_WORKSPACE=1` and runs no project commands

#### Scenario: Only the project folder is visible in the VM

- **WHEN** the VM lists its mounts and looks for the host home folder, SSH keys and Docker socket
- **THEN** the only host mount is the project folder and none of the others are present

### Requirement: Limited network exposure

The VM SHALL have no address reachable from the local network and SHALL forward no
ports to the host unless the provisioning script lists them.

#### Scenario: VM services are not exposed

- **WHEN** a test server listens on all interfaces inside the VM on an unlisted port
- **THEN** connecting from the host to that port on localhost and on the host's LAN address fails
