# Cache server

## ADDED Requirements

### Requirement: Memory is accounted as allocated

The L2 server SHALL count each shard's table and policy allocations as they are,
together with every entry's key, value and per-entry costs, and SHALL keep that
total within the memory limit outside a table resize.

#### Scenario: Allocated memory stays under the limit

- **WHEN** writers fill the store far past its limit with values of varying size
- **THEN** after every write the accounted total, which includes the real table and policy allocations, stays at or under the limit

#### Scenario: More entries fit than with worst-case accounting

- **WHEN** the store is filled with the same entries at the same limit as before this change
- **THEN** it holds more entries than worst-case accounting allowed
