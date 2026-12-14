# CLI

## ADDED Requirements

### Requirement: Ping can wait for the server

`perfcache ping --wait DURATION` SHALL retry until the server replies or
DURATION has passed.

#### Scenario: Ping waits for a server that starts late

- **WHEN** `perfcache ping --wait 10s` runs before a server listens on its address, and the server starts a moment later
- **THEN** it exits 0 and prints the address and a round-trip time

#### Scenario: Ping gives up after the wait

- **WHEN** `perfcache ping --wait 600ms` targets a port where nothing listens
- **THEN** it exits 3 after at least 600 ms and well before a second, and names the address and the last error on stderr

#### Scenario: An invalid wait is a usage error

- **WHEN** `--wait` is given a value that is not a duration
- **THEN** ping exits 2, names the option and sends nothing
