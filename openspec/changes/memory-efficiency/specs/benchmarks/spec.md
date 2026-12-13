# Benchmarks

## ADDED Requirements

### Requirement: perfcache's budget split is a reported setting

The efficiency suite SHALL take the share of the budget given to each perfcache L1
as a setting and SHALL report it.

#### Scenario: Report states the L1 share

- **WHEN** the efficiency suite runs against perfcache
- **THEN** the report states the L1 share used and the bytes given to each L1 and to the L2
