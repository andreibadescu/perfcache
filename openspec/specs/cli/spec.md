# cli Specification

## Purpose

The `perfcache` command: one binary that runs the L2 server, reads, writes and deletes keys on a running server, checks the connection, prints the server's metrics and runs a quick load test, with exit statuses scripts can rely on.

## Requirements

### Requirement: One binary runs the server

The `perfcache` binary SHALL run the L2 server as `perfcache server`, with the same
flags, environment variables, behaviour and exit statuses as the former
`perfcache-server` binary, which SHALL no longer be built.

#### Scenario: Server runs as a subcommand

- **WHEN** `perfcache server` starts on free ports and receives SIGTERM with requests in flight
- **THEN** it answers `/readyz`, every in-flight request gets a reply, and it exits 0 within the drain timeout, as the server scenarios require

#### Scenario: Invalid server setting exits 2

- **WHEN** `perfcache server` gets an invalid flag value or environment variable
- **THEN** it exits 2 and names the setting on stderr, and `perfcache server --help` lists every setting and its variable

#### Scenario: Benchmark starts the server through the CLI

- **WHEN** the lab benchmark runs perfcache
- **THEN** it starts `perfcache server`, no `perfcache-server` binary exists in the build, and the run completes without errors

### Requirement: Key commands against a running server

`get`, `set` and `del` SHALL read, write and delete one key on the server at
`--server` or `PERFCACHE_SERVER`, binary-safe, with exit statuses that tell
success, a missing key, misuse and an unreachable server apart.

#### Scenario: Set, get and delete a key

- **WHEN** `perfcache set` writes a binary value from stdin, `perfcache get` reads it, and `perfcache del` deletes it
- **THEN** `set` prints the new version, `get` prints exactly the written bytes, `del` exits 0, and a later `get` exits 1 with empty stdout

#### Scenario: A key set with a TTL expires

- **WHEN** `perfcache set KEY VALUE --ttl 200ms` runs and `perfcache get KEY` runs before and after 200 ms
- **THEN** the first `get` prints the value and the second exits 1

#### Scenario: Missing key exits 1

- **WHEN** `perfcache get` and `perfcache del` name a key the server does not hold
- **THEN** both exit 1 with empty stdout

#### Scenario: Address comes from the environment and the flag wins

- **WHEN** `PERFCACHE_SERVER` names the running server, and then names a closed port while `--server` names the running server
- **THEN** both commands reach the running server

#### Scenario: Unreachable server exits 3

- **WHEN** `get`, `set`, `del`, `ping`, `stats` and `bench` target a port where nothing listens
- **THEN** each exits 3 within its timeout and names the address on stderr

#### Scenario: Server error exits 3

- **WHEN** `perfcache set` is given a value larger than the server's maximum value size, below and above its frame limit
- **THEN** it exits 3 and names the value's size and the server's maximum on stderr

### Requirement: Connection and metrics commands

`ping` SHALL check the connection and report the round trip. `stats` SHALL print
the server's metrics from its HTTP port.

#### Scenario: Ping reports the round trip

- **WHEN** `perfcache ping` targets a running server
- **THEN** it exits 0 and prints the address and a round-trip time

#### Scenario: Stats prints the server's metrics

- **WHEN** `perfcache stats` runs after a `set` and a `get`
- **THEN** it exits 0 and prints the metric lines without comments, including `perfcache_requests_total` for both operations and `perfcache_memory_bytes`

### Requirement: Usage and help

Misuse SHALL exit 2 with the problem on stderr. Help SHALL list every subcommand
and its options.

#### Scenario: Help lists every subcommand

- **WHEN** `perfcache --help` and `perfcache get --help` run
- **THEN** both exit 0, the first lists every subcommand and the second the options of `get`

#### Scenario: Invalid usage exits 2

- **WHEN** the subcommand is unknown or missing, a key is missing, a flag is unknown or a value is invalid
- **THEN** the command exits 2, sends nothing to a server and names the problem on stderr

### Requirement: Quick load test

`perfcache bench` SHALL load a running server for a set time and report the
request rate, failures, read hit ratio and latency percentiles, and SHALL exit
non-zero when requests fail.

#### Scenario: Bench reports throughput and latency

- **WHEN** `perfcache bench` runs against a running server with 2 connections for 1 s
- **THEN** it exits 0 and reports a request count, a rate, 0 failed requests, a 100% read hit ratio and p50, p99, p999 and maximum latency
- **AND** the server's request counter rose by at least the reported request count

#### Scenario: Bench fails when the server goes away

- **WHEN** the server is killed while `perfcache bench` runs
- **THEN** bench stops, reports the lost connection on stderr and exits 3

#### Scenario: Refused requests fail the bench

- **WHEN** the server answers bench's reads with error frames
- **THEN** bench still prints its report, with the number of failed requests, and exits 3

### Requirement: Ping can wait for the server

`perfcache ping --wait DURATION` SHALL retry until the server replies or
DURATION has passed.

#### Scenario: Ping waits for a server that starts late

- **WHEN** `perfcache ping --wait 10s` runs before a server listens on its address, and the server starts a moment later
- **THEN** it exits 0 and prints the address and a round-trip time

#### Scenario: Ping gives up after the wait

- **WHEN** `perfcache ping --wait 600ms` targets a port where nothing listens
- **THEN** it exits 3 after at least 600 ms and within 1.5 s, and names the address and the last error on stderr

#### Scenario: An invalid wait is a usage error

- **WHEN** `--wait` is given a value that is not a duration
- **THEN** ping exits 2, names the option and sends nothing
