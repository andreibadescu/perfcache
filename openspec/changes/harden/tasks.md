# Tasks: harden the server and client

## 1. Tests first

- [x] 1.1 Write failing tests for every scenario: process tests for memory, connection limit, handshake timeout and accept backoff; client tests for deletes, limits and refresh; a store test for seeded hashing

## 2. Server

- [x] 2.1 Version and broadcast every delete
- [x] 2.2 Bound reply bytes and invalidation bytes per connection, add `--max-connections` with `TOO_MANY_CONNECTIONS`, and the handshake timeout
- [x] 2.3 Back off and rate-limit logs after accept errors on both listeners
- [x] 2.4 Seed the store's key hash at start

## 3. Client

- [x] 3.1 Honour the server's frame and value limits
- [x] 3.2 Make refresh call the loader and write to L2

## 4. Docs and verification

- [x] 4.1 Document the trust model, the memory bound and the new setting; correct the L1 example output and the benchmark wording
- [x] 4.2 Run `./check`, verify each scenario and record the evidence

## 5. Repairs

- [x] R1 Keep stalled connections within a stated memory bound (reserve the reply budget before building a reply, encode GET replies from the stored value, drop refused values before waiting, reserve the read buffer exactly, count invalidation overhead), and keep a refresh's value in L1 when its L2 write fails

- [x] R2 Refuse an oversized write by its header up to the frame limit's exact boundary and only with valid flags, write large replies from their own allocation, and let a failed refresh replace only the copy it found stale

## Evidence

- PASS | A client that never reads cannot grow the server | a_client_that_never_reads_cannot_grow_the_server (perfcache-cli tests/server.rs) at 0e46f89: 3 connections each pipeline 1,100 reads of a 512 KiB value and never read, against `--memory-limit 128Mi` | resident 4 MiB before and 11 MiB with the 3 stalled readers, and another client's PING is answered; before the fix the same test measured 1,545 MiB
- PASS | A subscriber that never reads gets a reset instead of growing | a_subscriber_that_never_reads_gets_a_reset_instead_of_growing: a stalled subscriber while another client writes 3,000 keys of 60 KB to a 64 MiB server | resident 68 MiB and perfcache_resets_sent_total at least 1; before the fix 239 MiB
- PASS | Connections beyond the limit are refused | connections_beyond_the_limit_are_refused with `--max-connections 4` | the fifth connection receives a TOO_MANY_CONNECTIONS error (code 6) and EOF, the 4 open ones answer PING, perfcache_connections_refused_total is 1, and a new connection works once they close; before the fix the fifth got no frame within 10 s
- PASS | A connection that never sends HELLO is closed | a_connection_that_never_sends_hello_is_closed (perfcache-server tests/server.rs) with a 200 ms handshake timeout | the server closes the silent connection between 150 ms and 3 s, and a new client still works; before the fix it waited out the 10 s test limit
- PASS | The file descriptor limit does not spin the server | the_file_descriptor_limit_does_not_spin_the_server: `ulimit -n 40`, 64 idle clients for 3 s | 10 ms of CPU and 2 accept-error lines in 3 s, and a new client connects after they leave; before the fix 3.04 s of CPU and 684,702 lines
- PASS | Placement differs between starts | store::tests::placement_is_seeded_per_store | two stores hash the same 64 keys differently, and 16,000 keys spread over 16 shards with more than 700 each; it failed before the seed was added
- PASS | Deleting a key L2 no longer holds invalidates the others | deleting_a_key_l2_no_longer_holds_invalidates_the_others (perfcache tests/coherence.rs): B caches a key, the store drops it without a broadcast as an eviction does, A deletes it | A's delete returns false and B's copy is gone; before the fix B kept it
- PASS | Large values round-trip through the client | large_values_round_trip_through_the_client: a server with 64 MiB frames and 32 MiB values, a 10,000,000-byte value written by A and read by B | B reads it byte for byte and neither client reconnects; before the fix B's read failed and it reconnected
- PASS | An oversized write is refused without reconnecting | an_oversized_write_is_refused_without_reconnecting: a 9 MiB set, above the 8 MiB frame limit, against a server whose value limit is 64 KiB | ClientError::Server with code 2 (value too large), no reconnect, still connected, and L1 still holds an earlier entry; before the fix the connection dropped
- PASS | Refresh calls the loader and updates other clients | refresh_calls_the_loader_and_updates_other_clients: A with refresh_after 200 ms, the loader switched from v1 to v2 after 300 ms | A's stale read returns v1 at once, the loader runs exactly once more in the background, A then holds v2, B's v1 copy is invalidated and B reads v2 from L2; before the fix the loader never ran again
- PASS | Server docs state the trust model and the memory bound | docs/src/server.md at 57e6888, built by scripts/docs | a Trust model section (no authentication or TLS, trusted clients only) and a Memory section with `memory-limit + max-connections × (max-frame + 16 KiB + max-value-size + max(1 MiB, max-value-size + 64 KiB) + 2 MiB)`, about 12 MiB a connection at the defaults, and the two new settings in the table
- PASS | Example output and memory claims are current | cargo run --example l1 in the container (6 CPUs), and docs/src/benchmarks.md | the page shows the real "1 entry, 90581 of 67108864 bytes used", and the benchmark page says the limit does not count allocator overhead, which Redis's used_memory includes. ./check exit 0 with 151 tests in 19 suites at 57e6888
- PASS | Stalled connections stay within the documented bound | stalled_connections_stay_within_the_documented_bound at acdea35: 8 connections at the default limits, each sending a refused write whose length field holds exactly 8 MiB (the largest frame allowed) and 4 reads of a 1 MiB value without reading; measured as peak resident memory, so copies alive only while a request is handled count | 9,252 to 9,253 KiB per connection in 3 runs against the documented 12,368 KiB; with the frame-boundary check reverted in a disposable copy, 12,839 to 13,762 KiB in 3 runs, all failing, but the independent recheck saw only 5 of 9 such runs fail, so this test guards the boundary loosely and the protocol unit test set_header_is_read_without_decoding pins SetHeader::fits at the exact boundary; before R1 the test (at 8,380,000 bytes, resident) measured 15,176 KiB
- PASS | A refresh whose L2 write fails keeps the loaded value | a_refresh_whose_write_is_refused_keeps_the_loaded_value (100 KB against a 64 KiB limit) and a_refresh_during_an_outage_keeps_the_loaded_value (server shut down), each with 20 reads within 100 ms after the key went stale | the loader runs twice in all (the load and one refresh) and the last read returns the refreshed value; with finish_replacing reverted in a disposable copy both fail with 21 loads
- PASS | R1 | review R1 at 693f970 found B1 (the documented 11 MiB per connection was exceeded: 17.5 MiB at the defaults) and B2 (a refresh whose L2 write failed dropped its value and reloaded on every stale read); fixed at 66cb880, 57a38d7 and 57e6888 | B1: GET replies take budget before copying the stored value once, refused values are skipped by header or dropped before waiting, the read buffer is reserved exactly and shrunk, the writer moves large replies instead of copying them, invalidations count 64 bytes of bookkeeping each, and the docs give the corrected bound, which the new test checks; B2: the refresh path replaces the stale copy with the loaded value unless an invalidation arrived, covered by two new tests. Lab A/B at 57e6888 against 0e46f89, alternating 3 runs each of perfcache bench (4 × 16, 10 s, server on CPUs 0-1): 1,411,013 to 1,452,882 requests/s against 1,295,748 to 1,375,590, p99 83.9 to 91.4 µs against 86.5 to 106.3 µs, 0 failed
- PASS | A failed refresh does not overwrite a newer write | a_failed_refresh_does_not_overwrite_a_newer_write: during a 300 ms refresh whose 100 KB value L2 refuses, the client writes "D3" | after the refresh, the client's L1 holds "D3" and the loader ran twice; with `replace == Some(cached.version)` reverted to `replace.is_some()` in a disposable copy the test fails, holding the 100 KB value
- PASS | R2 | recheck at 239ec5f left B1 open (a refused write whose total length was 1 to 4 bytes over the frame limit, but whose length field was within it, was still decoded: 14.8 to 15.0 MiB per connection) and listed N1 (a failed refresh replaced the client's own newer write), N2 (oversized writes with nonzero flags refused instead of closed) and N3 (a large reply after small ones briefly held twice); fixed at acdea35 | SetHeader::fits compares the length field with max-frame as decode does; the header path requires flags 0, so other frames still reach decode and close; the writer writes large replies from their own allocation in order; finish_replacing replaces only the version found stale when the refresh began. ./check exit 0 with 152 tests in 19 suites. Lab A/B against 0e46f89, alternating 3 runs: 1,265,320 to 1,486,287 requests/s against 1,263,707 to 1,448,377 with 100-byte values, and 187,637 against 158,736 with 64 KiB values, 0 failed
