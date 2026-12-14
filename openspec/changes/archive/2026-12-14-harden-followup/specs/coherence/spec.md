# Coherence

## ADDED Requirements

### Requirement: Resets follow the replies before them

The server SHALL write a reset after the replies it batches with it, and SHALL
resume invalidations once the reset is written.

#### Scenario: A key read after a reset is invalidated

- **WHEN** a subscriber's invalidations overflow while the server writes it a 16 MiB reply, it asks for a second large value, reads until the reset, then reads a key that another client then writes
- **THEN** the reset arrives after both large replies, and the subscriber receives the invalidation for that key
