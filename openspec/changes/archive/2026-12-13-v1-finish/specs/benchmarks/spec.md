# Benchmarks

## ADDED Requirements

### Requirement: Crashed suites are visible

A suite whose harness exits without writing a result SHALL be marked failed in the
report, and the run SHALL exit non-zero.

#### Scenario: Target lost during a run is reported

- **WHEN** the target container is killed while the harness is measuring it
- **THEN** the report lists that target and suite as failed with a reason and the run exits non-zero
