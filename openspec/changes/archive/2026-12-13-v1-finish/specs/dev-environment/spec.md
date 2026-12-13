# Development environment

## ADDED Requirements

### Requirement: One lab run at a time

`scripts/lab run` SHALL refuse to start while another run holds the lab lock, and
SHALL release the lock when it ends.

#### Scenario: Second lab run is refused

- **WHEN** `scripts/lab run` starts while another lab run is in progress
- **THEN** it exits 2 naming the lock, and the first run finishes normally

#### Scenario: Lock is released after a run

- **WHEN** a lab run ends, successfully or not
- **THEN** the lock folder no longer exists and the next run starts
