# Benchmarks

Third of four changes for perfcache v1. It depends on `l2-server-and-coherence`.

## Why

perfcache's claims are only as credible as the method behind them. A harness
that anyone can rerun, with pinned versions, equal limits and latency measured
including queueing, turns "faster" into evidence.

## Who benefits

- Hiring managers and engineers reviewing the project, who can rerun every number.
- The project itself, which gets data for decisions such as revisiting the server's
  threading model.

## What changes

- `perfcache-bench`: an open-loop load generator with HdrHistogram and a Zipf workload.
- Compose files that run Redis, Valkey and Dragonfly pinned by digest with equal
  CPU and memory limits on an internal network with no outbound access.
- Three suites: read latency, data source calls avoided during a stampede, and hit
  rate per MB. Each writes JSON and a Markdown report with environment details.

## Observable outcome

One command inside the development VM produces a report comparing perfcache, Redis,
Valkey and Dragonfly on the three headline results, with pinned digests, limits,
CPU model and the perfcache commit.

## Out of scope

Runs on hardware other than the development Mac, CI gating on wall-clock numbers,
and claims beyond what the report measures.
