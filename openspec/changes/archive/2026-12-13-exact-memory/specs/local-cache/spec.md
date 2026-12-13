# Local cache

## ADDED Requirements

### Requirement: L1 capacity bounds real allocations under churn

The L1 cache SHALL count its tables and eviction policy as allocated, together
with every entry's weight, and SHALL keep that total within its capacity outside a
table rebuild, however long it churns.

#### Scenario: L1 memory stays under its capacity under churn

- **WHEN** a bounded L1 is filled 20 times over its capacity
- **THEN** its entries' weights plus its real table and policy allocations never exceed the capacity

#### Scenario: L1 table stops growing at steady state

- **WHEN** a full L1 keeps replacing entries of the same size
- **THEN** its table allocation after 20 times its capacity in writes equals the allocation after 2 times
