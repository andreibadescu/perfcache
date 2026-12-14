# Tasks: finish hardening the server

## 1. Tests first

- [x] 1.1 Write failing tests for header refusal and reset ordering, and tests for the flags and large-reply fixes

## 2. Server

- [x] 2.1 Refuse early and server-only frames from their header, and drop decoded frames before awaiting errors
- [x] 2.2 Write resets and invalidations after the batch's replies

## 3. Verification

- [x] 3.1 Run `./check`, verify each scenario, correct the `harden` evidence for the reverted boundary check, and record the evidence

## 4. Repairs

- [ ] R1 Refuse unknown opcodes before the handshake and state header refusal exactly, drop a read's key before it waits for budget and add the small buffers to the memory formula, clear the overflow flag before writing the reset, and take at most 1 MiB of invalidations per batch

## Evidence

- PASS | Server-only and early frames are refused from their header | server_only_and_early_frames_are_refused_from_their_header (perfcache-cli tests/server.rs) at 9b716e4: a handshaken client sends only the 10-byte header of an 8 MiB REPLY, another sends only the header of an 8 MiB SET before HELLO | BAD_REQUEST and HANDSHAKE_REQUIRED respectively within 1 s, both connections closed, and a third client's PING answered; before the fix, and with the header check disabled in a disposable copy, the test fails waiting for an answer, because the server waited for the rest of the frame
- PASS | An oversized write with invalid flags closes the connection | an_oversized_write_with_invalid_flags_closes_the_connection (perfcache-server tests/server.rs): a 100 KB SET with flags 1 against a 64 KiB limit | BAD_REQUEST and EOF; with `set.flags == 0` removed from the header path in a disposable copy the test fails
- PASS | Large replies after small ones are not held twice | large_replies_after_small_ones_are_not_held_twice: 4 connections at a 32 MiB value limit each pipeline PING and two reads of a 32 MiB value without reading | 32 MiB per connection at the peak; with large replies copied into the write buffer in a disposable copy, 58 MiB and the test fails
- PASS | A key read after a reset is invalidated | a_key_read_after_a_reset_is_invalidated: a raw subscriber with an invalidation queue of 4 stalls on a 16 MiB reply while 10 writes overflow it, asks for a second 16 MiB read, reads to the reset, reads y, then another client writes y | the reset arrives after replies 2 and 3, and the subscriber receives the invalidation for y at the new version; at cbe091e it fails with replies [2] before the reset, and the same when the reset is written before the replies in a disposable copy. ./check exit 0 with 157 tests in 19 suites
