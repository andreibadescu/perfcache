# cache-server Specification

## Purpose

The L2 server: a shared, memory-bounded store with versioned entries, its own binary protocol, health and metrics endpoints, and a graceful drain on SIGTERM.

## Requirements

### Requirement: Versioned binary protocol

The server SHALL accept clients that send a supported protocol version in their
handshake and SHALL refuse others with an error naming the supported versions.

#### Scenario: Stored value round-trips

- **WHEN** a client sets a key with a value and a TTL, then gets it
- **THEN** it receives the same bytes, the remaining TTL and the entry version

#### Scenario: Incompatible client version is refused

- **WHEN** a client's handshake asks for an unsupported protocol version
- **THEN** the server replies with an error listing the supported versions and closes that connection

### Requirement: Pipelining

The server SHALL accept many requests on one connection before replying and SHALL
tag every reply with the request id it answers.

#### Scenario: Pipelined requests are all answered

- **WHEN** a client sends 10,000 mixed get, set and delete requests without waiting for replies
- **THEN** it receives exactly one reply per request id with the correct result

### Requirement: Robust input handling

Bad input from one connection SHALL NOT affect other connections or the stored data.

#### Scenario: Malformed frame closes only that connection

- **WHEN** one client sends a frame with an unknown opcode or a length beyond the frame limit
- **THEN** the server closes that connection and logs the reason
- **AND** other connected clients keep working

#### Scenario: Oversized value is rejected

- **WHEN** a client sets a value larger than the configured maximum value size
- **THEN** the server replies with a value-too-large error and the connection stays open

### Requirement: Memory limit

The server SHALL keep the accounted size of stored entries at or below its
configured memory limit by evicting entries.

#### Scenario: Memory limit triggers eviction

- **WHEN** clients write 5 times more data than the memory limit
- **THEN** the accounted size never exceeds the limit, writes keep succeeding
- **AND** the eviction counter in the metrics increases

### Requirement: Graceful shutdown

On SIGTERM the server SHALL stop accepting connections, finish requests already
received and exit within its configured drain timeout.

#### Scenario: SIGTERM drains in-flight requests

- **WHEN** the server receives SIGTERM while clients have requests in flight
- **THEN** every in-flight request gets a reply, new connections are refused
- **AND** the process exits with status 0 within the drain timeout

### Requirement: Drain answers requests still in transit

While draining, the server SHALL keep reading each open connection until it has
received nothing for 250 ms or the client closes it, and SHALL answer every
complete request it receives in that time, within the drain timeout.

#### Scenario: Requests arriving during the drain are answered

- **WHEN** a client sends half of 5,000 pipelined requests, the server receives SIGTERM and starts draining, and the client then sends the other half
- **THEN** every one of the 5,000 requests gets a reply and the server exits 0

#### Scenario: Idle connections close after the quiet period

- **WHEN** the server receives SIGTERM while one connection is idle
- **THEN** that connection is closed within 1 s and the process exits within 2 s, well before the drain timeout

### Requirement: Server limit bounds real allocations under churn

The L2 server SHALL count its tables and eviction policies as allocated, together
with every entry's key, value and header, and SHALL keep that total within its
memory limit outside a table rebuild.

#### Scenario: Server memory stays under its limit under churn

- **WHEN** the store is filled 25 times over its limit with values of 100 to 1,000 bytes, at 4 MiB and at 64 MiB
- **THEN** its entries plus its real table and policy allocations never exceed the limit, and `perfcache_memory_bytes` reports that total

#### Scenario: Server table stops growing at steady state

- **WHEN** a full store keeps replacing entries of the same size
- **THEN** its table allocation after 20 times its limit in writes equals the allocation after 2 times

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

### Requirement: Frames a client must not send are refused from their header

The server SHALL refuse any frame other than `HELLO` before the handshake,
including unknown opcodes, and a frame only servers send after it, as soon as
its 10-byte header arrives, without waiting for or decoding the rest, and SHALL
close the connection.

#### Scenario: Server-only and early frames are refused from their header

- **WHEN** one client sends, after its handshake, only the 10-byte header of an 8 MiB `REPLY` frame, and two others send, before their handshake, only the header of an 8 MiB `SET` and of an 8 MiB frame with an unknown opcode
- **THEN** the first receives `BAD_REQUEST` and the others `HANDSHAKE_REQUIRED` within a second, each connection is closed, and other clients keep working

#### Scenario: An oversized write with invalid flags closes the connection

- **WHEN** a client sends a `SET` over the value limit with flags 1
- **THEN** it receives `BAD_REQUEST` and the connection is closed

### Requirement: Large replies are written in place

The server SHALL write a large reply from its own allocation rather than copying
it into the write buffer.

#### Scenario: Large replies after small ones are not held twice

- **WHEN** 4 connections each pipeline a `PING` and two reads of a 32 MiB value, and never read
- **THEN** the server's peak resident memory grows by less than 48 MiB per connection

### Requirement: Log format

The server SHALL write its log lines as text by default, or as one JSON object
per line with `time`, `level` and `message` when configured, and SHALL refuse
an unknown format.

#### Scenario: JSON log lines parse

- **WHEN** the server runs with `--log-format json`, a client sends a malformed frame, and the server receives SIGTERM
- **THEN** every line on stderr is a JSON object with an RFC 3339 UTC `time`, a `level` and a `message`, including the startup, bad-frame and drain lines

#### Scenario: Unknown log format exits 2

- **WHEN** the server starts with `--log-format yaml`
- **THEN** it exits 2 and names the setting `log-format`

#### Scenario: Startup errors follow the log format

- **WHEN** the server is started with an invalid setting and `json` given by flag or variable
- **THEN** it exits 2 and its error is one JSON line with level `error` naming the setting
