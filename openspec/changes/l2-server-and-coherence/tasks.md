# Tasks: L2 server and coherence

## 1. Protocol

- [x] 1.1 Slot hashing and protocol frames with encode and decode, round-trip property tests and a fuzz target

## 2. L2 server

- [x] 2.1 Add `perfcache-server` with listener, handshake and version checks, frame limits
- [x] 2.2 GET, SET, DEL and PING with versions, TTLs and pipelining
- [x] 2.3 Memory accounting and eviction under the memory limit
- [x] 2.4 Configuration validation, `/healthz`, `/readyz` and `/metrics`
- [x] 2.5 Graceful shutdown on SIGTERM

## 3. Client and coherence

- [x] 3.1 Connection with pipelining and request id matching
- [x] 3.2 Invalidation broadcast with flush batching and per-connection queue limit with `RESET`
- [x] 3.3 Version check for invalidations that race a fetch, and own-write handling
- [x] 3.4 Outage handling: serve L1, call loaders, reconnect with backoff, clear L1 on reconnect
- [x] 3.5 Client metrics

## 4. Documentation

- [x] 4.1 Document running the server, the client example and the outage behavior in the README

## Repairs

- [x] R1 End fetch registrations when a request is cancelled, and detect connections that die without closing by sending heartbeats
- [x] R2 Clear L1 on a client's first connection too, so values loaded during a startup outage cannot outlive writes made before it connected

## Evidence

- PASS | Stored value round-trips | scripts/dev-vm run cargo test -p perfcache-server --test server stored_value_round_trips | SET of 8 binary bytes with a 60 s TTL, then GET: same bytes, same version as the SET reply, remaining TTL between 59 and 60 s; missing key gives NotFound with version 0
- PASS | Incompatible client version is refused | cargo test -p perfcache-server --test server incompatible_client_version_is_refused | HELLO version 99 gets ERROR UNSUPPORTED_VERSION "unsupported protocol version 99; supported versions: 1", then EOF
- PASS | Pipelined requests are all answered | cargo test -p perfcache-server --test server pipelined_requests_are_all_answered | 10,000 mixed GET, SET and DEL frames written in one buffer: exactly one reply per id, statuses and values match a model, and a following PING gets the next reply
- PASS | Malformed frame closes only that connection | cargo test -p perfcache-server --test server malformed_frame_closes_only_that_connection (server binary) | opcode 0x7e and a 64 MiB length each got ERROR BAD_REQUEST then EOF; stderr logged "closing after bad frame: unknown opcode 0x7e" and "frame length 67108864 exceeds the limit"; another connection then wrote and read normally
- PASS | Oversized value is rejected | cargo test -p perfcache-server --test server oversized_value_is_rejected | 65,537-byte value with a 64 KiB limit: ERROR VALUE_TOO_LARGE naming the size, PING on the same connection still answered, perfcache_value_too_large_total 1
- PASS | Memory limit triggers eviction | cargo test -p perfcache-server --test server memory_limit_triggers_eviction | 4 clients wrote 5,244,056 bytes into a 1 MiB limit; every SET replied Ok, sampled accounted size never above 1048576 (final 1,033,681), perfcache_evictions_total 139 and 4,257 writes refused by admission
- PASS | SIGTERM drains in-flight requests | cargo test -p perfcache-server --test process sigterm_drains_in_flight_requests, repeated 10 times | 5,000 pipelined requests then SIGTERM: all 5,000 answered, idle connection closed, new connections refused, exit 0 after 23 ms with a 5 s timeout. Without reading the socket buffer on drain the test fails. A stalled client makes /readyz return 503 and the process exit 0 at the 2 s timeout
- PASS | Write on one instance invalidates the others | scripts/dev-vm run cargo test -p perfcache --test coherence write_on_one_instance_invalidates_the_others, 3 runs | 500 rounds: B holds the value in L1, A writes, B polls get until it sees the new value. Measured from before A's write: p50 166-178 us, p99 230-417 us, max 2.9 ms, all below 5 ms
- PASS | Invalidation racing a fetch does not cache stale data | scripts/dev-vm run cargo test -p perfcache --test coherence invalidation_racing_a_fetch_does_not_cache_stale_data | a proxy held B's GET reply 200 ms while A's write and its invalidation passed; B returned the old fetched value to its caller, did not cache it, and its next read returned and cached A's value. Ignoring the invalidated version fails the test
- PASS | Slow subscriber gets a full reset | scripts/dev-vm run cargo test -p perfcache --test coherence slow_subscriber_gets_a_full_reset | proxy stopped reading for B while A wrote 2,000 16 KiB keys with a queue limit of 100: the server dropped the queue and sent 2 resets (one per overflow, 262 invalidations delivered instead of 2,000); after resuming, B read both, cleared its whole L1 and reloaded from L2
- PASS | L1 keeps serving during an L2 outage | scripts/dev-vm run cargo test -p perfcache --test coherence outage_serves_l1_calls_loaders_and_reconnect_clears_l1 | server stopped; B kept returning its cached value every 50 ms until 1.2 s of its 1.5 s TTL, and after the TTL get returned Unavailable
- PASS | Misses go to the loader during an outage | scripts/dev-vm run cargo test -p perfcache --test coherence outage_serves_l1_calls_loaders_and_reconnect_clears_l1 | with L2 down, 50 concurrent get_or_load calls for a new key ran the loader once and all returned its value with no error; the value was cached in L1 only
- PASS | Reconnect clears L1 | scripts/dev-vm run cargo test -p perfcache --test coherence outage_serves_l1_calls_loaders_and_reconnect_clears_l1, 3 runs | server restarted on the same port: B reconnected 0.7-1.2 s later (limit 2 s), metrics.reconnects 1, L1 entry count 0, and reads went to the new, empty server. Not clearing on reconnect fails the test
- PASS | R1 | self-review found that a cancelled get or set left its fetch registration behind, and that a server that stopped answering without closing the socket was never replaced. cargo test -p perfcache --lib dropped_registration_is_ended and --test coherence connection_that_stops_answering_is_replaced, 3 runs | dropping a registration now ends it, which the unit test checks and which fails without the Drop. With the proxy stalled, B noticed in 3.01 s (heartbeat 1 s, timeout 1 s), kept serving L1, reconnected once unstalled and cleared L1; without the heartbeat it never notices
- PASS | R2 | independent final review of 7693746 (blocker F1) found that only connections after the first cleared L1, so a value loaded with version 0 while the client started during an outage survived a write made before it connected. cargo test -p perfcache --test coherence first_connection_after_a_cold_start_outage_clears_l1, then the whole coherence suite 3 times | before the fix A still served "loaded" after connecting (left Some("loaded"), right None); after it A drops the version-0 copy on its first connection and reads "new" from L2; reconnects are still counted only after the first connection; 7 of 7 coherence tests pass in 3 runs; ./check passes with 108 tests
