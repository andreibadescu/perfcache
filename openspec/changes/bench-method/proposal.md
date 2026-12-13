# Measure what the cache does, not the harness

## Why

The v1 report understated perfcache and measured the wrong thing for hit rate:

- Every request started as a Tokio task spawned from the generator thread. That
  costs about 20 µs, so perfcache's p50 of 20.8 µs was mostly harness, while an
  L1 hit takes about 0.3 µs.
- The hit-rate trace touched about 391,000 keys, which fit in memory for every
  RESP server at both limits. The suite compared memory footprint, not eviction.

## Who benefits

- Readers of the report, who see what an application would see: in-process hits
  at in-process cost, and eviction quality under real memory pressure.

## What changes

- The latency suite answers perfcache reads that hit L1 synchronously on the
  generator thread, as an application would, and still spawns a task for every
  request that needs the network, for every target. The report shows the share of
  reads served in process and the measured cost of starting a network request.
- The hit-rate suite replays 8,000,000 requests over 16,000,000 keys by default,
  about 2 GiB of data, and the report shows the trace's ceiling (the best possible
  hit rate) and flags a limit at which a target did not fill its memory.

## Observable outcome

A full run reports perfcache's hot-read latency near its L1 cost, the harness
floor for network requests, and hit rates below the ceiling for every target at
512 MiB and 1 GiB.

## Out of scope

Changes to perfcache itself, other workloads, and other hardware.
