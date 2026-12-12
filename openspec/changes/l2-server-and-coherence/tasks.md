# Tasks: L2 server and coherence

## 1. Protocol

- [ ] 1.1 Slot hashing and protocol frames with encode and decode, round-trip property tests and a fuzz target

## 2. L2 server

- [ ] 2.1 Add `perfcache-server` with listener, handshake and version checks, frame limits
- [ ] 2.2 GET, SET, DEL and PING with versions, TTLs and pipelining
- [ ] 2.3 Memory accounting and eviction under the memory limit
- [ ] 2.4 Configuration validation, `/healthz`, `/readyz` and `/metrics`
- [ ] 2.5 Graceful shutdown on SIGTERM

## 3. Client and coherence

- [ ] 3.1 Connection with pipelining and request id matching
- [ ] 3.2 Invalidation broadcast with flush batching and per-connection queue limit with `RESET`
- [ ] 3.3 Version check for invalidations that race a fetch, and own-write handling
- [ ] 3.4 Outage handling: serve L1, call loaders, reconnect with backoff, clear L1 on reconnect
- [ ] 3.5 Client metrics

## 4. Documentation

- [ ] 4.1 Document running the server, the client example and the outage behavior in the README

## Evidence

- BLOCKED | Stored value round-trips | not run | not implemented yet
- BLOCKED | Incompatible client version is refused | not run | not implemented yet
- BLOCKED | Pipelined requests are all answered | not run | not implemented yet
- BLOCKED | Malformed frame closes only that connection | not run | not implemented yet
- BLOCKED | Oversized value is rejected | not run | not implemented yet
- BLOCKED | Memory limit triggers eviction | not run | not implemented yet
- BLOCKED | SIGTERM drains in-flight requests | not run | not implemented yet
- BLOCKED | Write on one instance invalidates the others | not run | not implemented yet
- BLOCKED | Invalidation racing a fetch does not cache stale data | not run | not implemented yet
- BLOCKED | Slow subscriber gets a full reset | not run | not implemented yet
- BLOCKED | L1 keeps serving during an L2 outage | not run | not implemented yet
- BLOCKED | Misses go to the loader during an outage | not run | not implemented yet
- BLOCKED | Reconnect clears L1 | not run | not implemented yet
