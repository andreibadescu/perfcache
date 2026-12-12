# L2 server and coherence

Second of four changes for perfcache v1. It depends on `dev-env-and-l1`.

## Why

An in-process cache on its own serves stale data once another application
instance writes. A shared L2 server that pushes invalidations lets every instance
keep nanosecond L1 reads while seeing other instances' writes within milliseconds.

## Who benefits

Teams running several instances of a Rust service against shared data, who want
in-process read latency without stale reads across instances.

## What changes

- `perfcache-core` gains slot hashing and the binary protocol: frames, codec,
  round-trip property tests and a fuzz target.
- `perfcache-server`: a single-node L2 server with versioned entries, pipelining,
  a memory limit with eviction, health and metrics endpoints, configuration
  validation and graceful shutdown.
- The `perfcache` client connects to L2, applies pushed invalidations, guards
  against invalidations that race a fetch, and has defined behavior during outages
  and for slow subscribers.

## Observable outcome

Two client instances share one server. A write on one is seen by the other within
5 ms at p99 on the development VM. Stopping the server leaves L1 serving until TTL,
and restarting it clears L1 on reconnect.

## Out of scope

Sharding, replication, failover, persistence, authentication, TLS, comparisons with
other caches, container images and Helm.
