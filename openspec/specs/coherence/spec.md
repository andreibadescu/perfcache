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
