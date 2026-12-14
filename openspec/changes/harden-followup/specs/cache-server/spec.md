# Cache server

## ADDED Requirements

### Requirement: Frames a client must not send are refused from their header

The server SHALL refuse a frame other than `HELLO` before the handshake, and a
frame only servers send after it, as soon as its opcode arrives, without waiting
for or decoding the rest, and SHALL close the connection.

#### Scenario: Server-only and early frames are refused from their header

- **WHEN** one client sends, after its handshake, only the 10-byte header of an 8 MiB `REPLY` frame, and another sends only the header of an 8 MiB `SET` before its handshake
- **THEN** the first receives `BAD_REQUEST` and the second `HANDSHAKE_REQUIRED` within a second, each connection is closed, and other clients keep working

#### Scenario: An oversized write with invalid flags closes the connection

- **WHEN** a client sends a `SET` over the value limit with flags 1
- **THEN** it receives `BAD_REQUEST` and the connection is closed

### Requirement: Large replies are written in place

The server SHALL write a large reply from its own allocation rather than copying
it into the write buffer.

#### Scenario: Large replies after small ones are not held twice

- **WHEN** 4 connections each pipeline a `PING` and two reads of a 32 MiB value, and never read
- **THEN** the server's peak resident memory grows by less than 48 MiB per connection
