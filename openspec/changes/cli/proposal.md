# One `perfcache` command

## Why

The server is a separate `perfcache-server` binary, and nothing else on the command
line talks to a running server. Checking a key, the server's health or its
throughput needs a test program or raw HTTP.

## Who benefits

- Operators and developers: one binary that runs the server, reads, writes and
  deletes keys, checks the connection, shows the server's metrics and runs a
  quick load test.
- Maintainers: the process-level server tests and the benchmark use the same
  binary that operators run.

## What changes

- A new `crates/perfcache-cli` package builds one `perfcache` binary with the
  subcommands `server`, `get`, `set`, `del`, `ping`, `stats` and `bench`.
- `perfcache server` takes the settings `perfcache-server` took, with the same
  environment variables, behaviour and exit codes. The `perfcache-server` binary
  goes away and `perfcache-server` becomes a library only.
- `get`, `set`, `del` and `ping` speak the wire protocol on one connection without
  an L1. `stats` reads the server's existing `/metrics`. `bench` is a short
  closed-loop load test against a running server. It is not the comparison
  benchmark.
- The benchmark scripts start perfcache with `perfcache server`. The README
  documents the command.

## Observable outcome

`perfcache set k v`, `perfcache get k`, `perfcache del k`, `perfcache ping`,
`perfcache stats` and `perfcache bench` work against a running `perfcache server`.
Exit statuses tell scripts whether a command succeeded, found nothing, was used
wrongly or could not reach the server.

## Out of scope

- Settings profiles (step 4), server performance work (step 5) and long-running
  load or soak tests (step 6).
- Protocol changes, an interactive shell, a Redis-compatible command set, and
  shell completion.
- Reading through an L1. The two-tier client stays a library API.
