# Cache server

## ADDED Requirements

### Requirement: Bounded per-connection memory

The server SHALL bound the memory each connection can hold, SHALL refuse
connections beyond a configured limit, and SHALL close connections that do not
complete the handshake in time.

#### Scenario: A client that never reads cannot grow the server

- **WHEN** three connections each pipeline 1,100 reads of a 512 KiB value and never read the replies, against a server with a 128 MiB memory limit
- **THEN** the server's resident memory stays below 400 MiB, and another client's requests are still answered

#### Scenario: Stalled connections stay within the documented bound

- **WHEN** 8 connections at the default limits each send a refused write as large as the frame limit allows and 4 reads of a 1 MiB value, and never read
- **THEN** the server's peak resident memory grows by less than the documented worst case per connection

#### Scenario: A subscriber that never reads gets a reset instead of growing

- **WHEN** a subscriber stops reading while another client writes 3,000 keys of 60 KB each to a server with a 64 MiB memory limit
- **THEN** the server's resident memory stays below 150 MiB and its reset counter rises

#### Scenario: Connections beyond the limit are refused

- **WHEN** `--max-connections` connections are open and one more connects
- **THEN** that one receives a `TOO_MANY_CONNECTIONS` error and is closed, the open ones keep working, and `perfcache_connections_refused_total` rises

#### Scenario: A connection that never sends HELLO is closed

- **WHEN** a client connects and sends nothing
- **THEN** the server closes the connection after the handshake timeout

### Requirement: Accept errors back off

The server SHALL back off after failing to accept a connection and SHALL limit
how often it logs such failures.

#### Scenario: The file descriptor limit does not spin the server

- **WHEN** the server runs with a file descriptor limit of 40 and 64 idle clients connect for 3 s
- **THEN** it uses under 0.5 s of CPU time, logs fewer than 20 accept errors, and accepts new connections once the clients leave

### Requirement: Seeded key hashing

The server SHALL place keys with a hash seeded at random on every start.

#### Scenario: Placement differs between starts

- **WHEN** two stores are created
- **THEN** the same keys hash differently in each, and keys still spread across shards
