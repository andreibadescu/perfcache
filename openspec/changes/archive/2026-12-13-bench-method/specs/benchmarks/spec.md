# Benchmarks

## ADDED Requirements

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
