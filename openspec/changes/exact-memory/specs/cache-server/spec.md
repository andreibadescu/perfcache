# Cache server

## ADDED Requirements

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
