# coherence Specification

## Purpose

How client L1 caches stay consistent through the L2 server: invalidations pushed after every write, races and resets that never leave stale data cached, and behavior during L2 outages and reconnects.

## Requirements

### Requirement: Invalidation on write

A write or delete through any client SHALL remove the key from the L1 of every
other connected client.

#### Scenario: Write on one instance invalidates the others

- **WHEN** instances A and B both hold a key in L1 and A writes a new value
- **THEN** B's reads return the new value within 5 ms at p99 on the development VM

#### Scenario: Invalidation racing a fetch does not cache stale data

- **WHEN** B's fetch of a key from L2 is delayed and A writes the key while the fetch is in flight
- **THEN** B does not keep the older fetched value in L1
- **AND** B's next read returns A's value

### Requirement: Slow subscribers

The server SHALL bound the invalidations queued for each client.

#### Scenario: Slow subscriber gets a full reset

- **WHEN** a client stops reading and its invalidation queue passes the configured limit
- **THEN** the server drops the queue and sends that client a single reset message
- **AND** the client clears its whole L1 when it reads the reset

### Requirement: Behavior when L2 is unreachable

When the connection to L2 is lost, the client SHALL keep serving L1 entries until
their TTL, send misses to the application's loader, reconnect with backoff and
clear its whole L1 once reconnected.

#### Scenario: L1 keeps serving during an L2 outage

- **WHEN** the L2 server is stopped while a client holds keys in L1
- **THEN** reads of those keys keep returning their values until their TTL passes

#### Scenario: Misses go to the loader during an outage

- **WHEN** L2 is unreachable and `get_or_load` is called for a key not in L1
- **THEN** the loader runs once, its value is returned and no L2 error reaches the caller

#### Scenario: Reconnect clears L1

- **WHEN** L2 becomes reachable again after an outage
- **THEN** the client reconnects within its backoff limit and clears its whole L1
- **AND** the reconnect is counted in the client metrics

### Requirement: Deletes reach every client

A delete through any client SHALL remove the key from the L1 of every other
connected client, whether or not L2 still holds the key.

#### Scenario: Deleting a key L2 no longer holds invalidates the others

- **WHEN** client B caches a key, L2 evicts it, and client A deletes it
- **THEN** B's next read misses its L1

### Requirement: The client honours the server's limits

The two-tier client SHALL read replies up to the frame limit the server
announces and SHALL refuse values above the server's value limit without
dropping its connection.

#### Scenario: Large values round-trip through the client

- **WHEN** the server allows 32 MiB values and 64 MiB frames, and a client writes and another reads a 10 MB value
- **THEN** the reader gets the value byte for byte and neither client reconnects

#### Scenario: An oversized write is refused without reconnecting

- **WHEN** a client writes a 9 MiB value to a server with the default limits
- **THEN** the write fails with the value-too-large error code, the client does not reconnect, and its L1 keeps its entries

### Requirement: Two-tier refresh reloads from the data source

When `refresh_after` passes, the two-tier client SHALL call the loader in the
background and write its value to L2, even while L2 holds the key.

#### Scenario: Refresh calls the loader and updates other clients

- **WHEN** a key loaded by client A becomes stale while L2 still holds it, and the loader now returns a new value
- **THEN** A's next `get_or_load` returns the old value at once, the loader runs once in the background, and A and client B then read the new value

#### Scenario: A refresh whose L2 write fails keeps the loaded value

- **WHEN** a stale key is refreshed while L2 is down, or with a value larger than L2 accepts, and 20 reads follow within one refresh period
- **THEN** the loader runs once for the refresh and the later reads return its value from L1

#### Scenario: A failed refresh does not overwrite a newer write

- **WHEN** a client writes a key while a refresh of that key is loading a value L2 then refuses
- **THEN** the client's L1 keeps the value it wrote

### Requirement: Resets follow the replies before them

The server SHALL write a reset after the replies it batches with it, and SHALL
resume invalidations once the reset is written.

#### Scenario: A key read after a reset is invalidated

- **WHEN** a subscriber's invalidations overflow while the server writes it a 16 MiB reply, it asks for a second large value, reads until the reset, then reads a key that another client then writes
- **THEN** the reset arrives after both large replies, and the subscriber receives the invalidation for that key
