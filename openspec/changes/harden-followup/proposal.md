# Finish hardening the server

## Why

The independent recheck of `harden` left two proven defects after its last
repair round, and two of its fixes untested:

- A frame only servers send, such as an 8 MiB `REPLY`, is decoded, copying its
  payload, and held while its error waits for a stalled writer: about 17 MiB per
  connection against the documented 12 MiB. Before the handshake, any large
  frame is decoded the same way.
- The writer now writes a reset before the replies of the same batch and clears
  the subscriber's overflow flag only after all of them. A subscriber that reads
  the reset and then reads a key can miss that key's next invalidation and keep
  a stale copy.
- Refusing an oversized write with nonzero flags, and writing large replies from
  their own allocation, have no tests.

## Who benefits

Operators running the server with untrusted or misbehaving clients, and every
two-tier client after a reset.

## What changes

- The server refuses a frame from its header, as soon as its 10 header bytes
  arrive and without waiting for or decoding the rest: before the handshake
  anything but `HELLO`, unknown opcodes included, after it any frame only servers
  send. The connection is closed, as
  today. Decoded frames are dropped before an error is awaited.
- The writer writes resets and invalidations after the batch's replies, so the
  overflow flag clears with the write that carries the reset.
- Tests for both, and for the two untested fixes. The `harden` evidence row for
  the reverted boundary check is corrected to match the recheck.

## Out of scope

Settings profiles, distribution and anything else on the roadmap.
