# Local cache

## ADDED Requirements

### Requirement: One implementation of the memory rules

The L1 cache and the L2 server SHALL account memory, grow and rebuild tables and
fit their policies through one shared implementation.

#### Scenario: Both caches keep their memory guarantees through the shared code

- **WHEN** the L1 and L2 churn and small-capacity tests run against the shared implementation
- **THEN** they pass unchanged, and the benchmark's hit rates match the last reviewed run

#### Scenario: No long-function exceptions remain

- **WHEN** the workspace is linted
- **THEN** it passes with no `clippy::too_many_lines` exception left in the code
