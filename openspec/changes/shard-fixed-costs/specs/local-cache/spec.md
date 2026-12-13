# Local cache

## ADDED Requirements

### Requirement: Read buffers count against the capacity

Each L1 shard's read buffer SHALL count in `memory_used` and against the shard's
capacity, sized so that small caches still fit.

#### Scenario: Read buffers are counted

- **WHEN** an empty cache of 1 MiB with 16 shards reports its memory
- **THEN** `memory_used` includes 16 read buffers of 256 slots, 32 KiB, and stays at or under the capacity

#### Scenario: Small caches still fit with their read buffers

- **WHEN** caches from 256 bytes to 64 KiB are filled past their capacity
- **THEN** `memory_used`, read buffers included, never exceeds the capacity
