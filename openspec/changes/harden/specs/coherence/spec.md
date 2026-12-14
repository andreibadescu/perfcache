# Coherence

## ADDED Requirements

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
