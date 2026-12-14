# Tasks: harden the server and client

## 1. Tests first

- [ ] 1.1 Write failing tests for every scenario: process tests for memory, connection limit, handshake timeout and accept backoff; client tests for deletes, limits and refresh; a store test for seeded hashing

## 2. Server

- [ ] 2.1 Version and broadcast every delete
- [ ] 2.2 Bound reply bytes and invalidation bytes per connection, add `--max-connections` with `TOO_MANY_CONNECTIONS`, and the handshake timeout
- [ ] 2.3 Back off and rate-limit logs after accept errors on both listeners
- [ ] 2.4 Seed the store's key hash at start

## 3. Client

- [ ] 3.1 Honour the server's frame and value limits
- [ ] 3.2 Make refresh call the loader and write to L2

## 4. Docs and verification

- [ ] 4.1 Document the trust model, the memory bound and the new setting; correct the L1 example output and the benchmark wording
- [ ] 4.2 Run `./check`, verify each scenario and record the evidence

## Evidence
