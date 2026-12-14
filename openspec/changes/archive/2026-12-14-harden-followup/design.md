# Design: finish hardening the server

- **Header refusal.** `protocol::peek_header` reads a frame's opcode, as an
  `Opcode` that says whether clients send it, and its request id, once the
  10-byte header has arrived; the error frame needs the id. The read loop checks
  it before `peek_set` and `decode`: before the handshake anything but `HELLO`,
  unknown opcodes included, gets `HANDSHAKE_REQUIRED`, and after it a
  server-only frame gets `BAD_REQUEST`, both with the same log lines and
  frame-error count as today, and the connection closes without reading the
  rest. Unknown opcodes after the handshake keep going through `decode`, which
  names them in its error and refuses them before copying anything. `GET` and `DEL`
  keys are length-checked before they are copied, and `SET` values over the limit
  are already refused by `peek_set`, so every frame that is decoded copies at
  most one value of `max_value_size` or a key of 64 KiB, as the memory bound
  states. The handler's remaining error paths drop the decoded frame before
  awaiting the reply budget.
- **Reset ordering.** `take_push` only records a reset. After `write_replies` has
  written the batch's replies, `overflowed` is cleared, then the reset and the
  batch's invalidations are written. Invalidations queued from then on follow
  the reset, so none is lost between the client reading the reset and reading a
  key again; a client still stalled may get one more reset. The writer takes at
  most 1 MiB of invalidations per batch.
  Every invalidation dropped while the flag was set belongs to a write that
  happened before the reset was written; a reply read before the reset is
  discarded by the client's generation check, and a key read after it is
  invalidated normally.
- **Tests.** Header refusal: the server answers a lone 10-byte header of an 8 MiB
  frame at once, which it could not do while waiting for the rest. Reset
  ordering: a raw subscriber stalls on a 16 MiB reply, overflows, asks for a
  second large value, then reads a key after the reset and expects its
  invalidation. Flags: an oversized `SET` with flags 1 closes the connection.
  Large replies: peak memory per stalled connection stays under 1.5 times the
  value it reads.
- **Recovery.** No state.
