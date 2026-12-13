# Development environment

## ADDED Requirements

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
