# Development environment and L1 cache

First of four changes for perfcache v1. The others are `l2-server-and-coherence`,
`benchmarks` and `delivery`.

## Why

Every later change needs an isolated, reproducible place to build, test and
benchmark, and the L1 cache is the part of perfcache that delivers nanosecond
reads. Building the L1 first gives the first testable result: a bounded
in-process cache that keeps hot keys and protects the data source from stampedes.

## Who benefits

- Rust services that need a bounded in-process cache with one load per key.
- The developer, who gets a VM where `./check` is the single gate.

## What changes

- `scripts/dev-vm` creates and provisions a dedicated Colima VM with pinned tools,
  only the project folder mounted and limited network exposure.
- A Cargo workspace with `perfcache-core` (eviction policy) and `perfcache` (L1 cache).
- `quality` runs strict formatting, lint, build and tests.
- L1 cache: W-TinyLFU eviction, byte capacity, TTLs, `get_or_load` with one load per
  key, stale-while-revalidate, and micro-benchmarks against `moka`.

## Observable outcome

Inside the VM, `./check` passes from a clean checkout. The scenario tests show hot
keys surviving a scan, one load for 1,000 concurrent misses, and stale values
served during refresh. A micro-benchmark prints L1 hit latency next to `moka`.

## Out of scope

The L2 server, network protocol and coherence, comparisons with other caches,
container images, Helm and CI. Those come in the next three changes.
