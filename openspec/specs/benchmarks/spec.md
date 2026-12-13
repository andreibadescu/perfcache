# benchmarks Specification

## Purpose

A rerunnable comparison of perfcache with Redis, Valkey and Dragonfly under equal, pinned limits: read latency, data source calls during a stampede and hit rate per megabyte, with failures visible in the report and the exit status.

## Requirements

### Requirement: Fair and reproducible comparisons

The harness SHALL run the same workload against every target with pinned image
digests and equal CPU and memory limits, generate load open-loop at a fixed arrival
rate so latency includes queueing, and record versions, limits and hardware in the
report.

#### Scenario: Latency report compares all targets

- **WHEN** the latency suite runs a Zipf-distributed 95% read workload against perfcache, Redis, Valkey and Dragonfly
- **THEN** the report shows p50, p99 and p999 read latency and achieved throughput for each target
- **AND** it records image digests, resource limits, CPU model and the perfcache commit

#### Scenario: Stampede report counts data source calls

- **WHEN** 1,000 concurrent readers hit a hot key as it expires, with a simulated data source taking 2 ms per load
- **THEN** the report shows data source calls for perfcache `get_or_load` and for plain cache-aside against each other target

#### Scenario: Hit rate per MB report

- **WHEN** the efficiency suite replays a skewed key trace at several memory limits
- **THEN** the report shows hit rate per MB of total cache memory for each target
- **AND** perfcache memory counts L1 in every instance plus L2

### Requirement: Failed targets are visible

A target that fails to start or errors during a run SHALL be marked failed in the
report and SHALL make the run exit non-zero.

#### Scenario: Unavailable target is reported, not hidden

- **WHEN** one target's container fails its health check
- **THEN** the report marks that target failed with the reason, other targets still run
- **AND** the harness exits with a non-zero status

### Requirement: Crashed suites are visible

A suite whose harness exits without writing a result SHALL be marked failed in the
report, and the run SHALL exit non-zero.

#### Scenario: Target lost during a run is reported

- **WHEN** the target container is killed while the harness is measuring it
- **THEN** the report lists that target and suite as failed with a reason and the run exits non-zero

### Requirement: Latency separates the cache from the harness

The latency suite SHALL time perfcache reads served by L1 without starting a task,
SHALL start network requests the same way for every target, and SHALL report the
share of reads served in process and the harness's own cost of starting a network
request.

#### Scenario: In-process hits are timed at their own cost

- **WHEN** the latency suite runs against perfcache
- **THEN** the report shows the share of reads served in process and a p50 below the harness floor for network requests

#### Scenario: Harness floor is reported

- **WHEN** the latency suite runs against any target
- **THEN** the report shows the p50 and p99 time from spawning a task to its first run, measured during the same repeats

### Requirement: Hit rate is measured under memory pressure

The efficiency suite SHALL by default replay a trace larger than every memory
limit, SHALL report the trace's ceiling hit rate, and SHALL flag a target that did
not fill its memory limit.

#### Scenario: Default trace makes every target evict

- **WHEN** the efficiency suite runs with its defaults at 512 MiB and 1 GiB
- **THEN** every RESP target reports used memory of at least 90% of the limit and a hit rate below the trace's ceiling, and the report shows that ceiling

#### Scenario: Trace that fits in memory is flagged

- **WHEN** the efficiency suite runs with a trace smaller than a limit, as in a quick run
- **THEN** the report marks each target that did not fill its limit as not evicting

### Requirement: perfcache's budget split is a reported setting

The efficiency suite SHALL take the share of the budget given to each perfcache L1
as a setting and SHALL report it.

#### Scenario: Report states the L1 share

- **WHEN** the efficiency suite runs against perfcache
- **THEN** the report states the share given to each L1 and the share left to the L2
