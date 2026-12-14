# Harden the server and client for publication

## Why

A review of the whole repository before publication found defects that untrusted
or unlucky clients can trigger:

- A delete does not reach other clients when L2 no longer holds the key, so they
  serve the deleted value until their TTL.
- One connection can make the server hold far more memory than its limit: up to
  1,024 queued replies of any size, unbounded invalidation keys, and no limit on
  connections or on time before the handshake.
- At the file descriptor limit the accept loop spins and writes about half a
  million log lines a second.
- The two-tier client ignores the frame and value limits the server announces,
  so a large value drops the connection and clears L1.
- `refresh_after` in the two-tier client never calls the loader while L2 holds
  the key, so it never refreshes.
- The server hashes keys with a fixed seed, so clients can choose colliding keys.

## Who benefits

Operators running perfcache next to many application instances, and users of
the two-tier client.

## What changes

- The server always versions and broadcasts a delete, even for an absent key.
- Each connection holds a bounded number of reply bytes; the reader waits for the
  writer beyond it. Each subscriber's queued invalidation keys are bounded in
  bytes as well as count, with the existing reset beyond either. A new
  `--max-connections` setting (default 1,024) refuses extra connections with a
  `TOO_MANY_CONNECTIONS` error, and a connection must send `HELLO` within 10 s.
- Both listeners back off after accept errors, and log them at most once a second.
- The store hashes keys with a random seed chosen at start.
- The two-tier client reads replies up to the server's frame limit and refuses
  values above its value limit without touching the connection.
- In the two-tier client, a refresh calls the loader and writes the result to L2,
  which updates the other clients.
- The docs state the trust model (no authentication or TLS: private networks
  only) and the server's worst-case memory, and correct the stale L1 example
  output and the benchmark's memory wording.

## Out of scope

Authentication and TLS, settings profiles (next change), and the container image
and Helm chart (a later change).
