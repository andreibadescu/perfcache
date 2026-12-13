# Local cache

## ADDED Requirements

### Requirement: Small caches stay within their capacity

A cache SHALL use no more memory than its capacity from the moment it is created,
whatever its capacity and requested shard count.

#### Scenario: Small capacity stays within bounds

- **WHEN** caches are built with capacities from 256 bytes to 64 KiB, with the default and with 64 requested shards
- **THEN** `memory_used` is at most the capacity when empty and after writes that overflow it

#### Scenario: Requested shards are capped for small capacities

- **WHEN** a cache of 128 KiB is built with 64 requested shards
- **THEN** it uses 2 shards, so each gets 64 KiB
