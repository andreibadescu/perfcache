# Documentation

## ADDED Requirements

### Requirement: Tuning guide

The documentation SHALL explain every server setting with its default, when to
change it and why, SHALL show how to size a deployment, and SHALL record why
there are no profiles.

#### Scenario: Profiles are decided by measurement

- **WHEN** the server runs at 16, 64 and 256 shards in the lab
- **THEN** its fixed memory, hit rate per MB and throughput are recorded, and the Tuning page states them and why no profile ships

#### Scenario: Every server setting is on the Tuning page

- **WHEN** a test reads `perfcache server --help`
- **THEN** every flag it lists appears on the Tuning page

#### Scenario: A missing setting fails the check

- **WHEN** a setting's flag is missing from the Tuning page
- **THEN** the test fails and names it

#### Scenario: The sizing example follows the documented bound

- **WHEN** the worked example is recomputed from the formula on the L2 server page
- **THEN** its worst-case and typical figures match
