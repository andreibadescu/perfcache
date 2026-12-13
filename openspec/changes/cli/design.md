# Design: one `perfcache` command

- **Package.** `crates/perfcache-cli` builds the binary `perfcache` (`doc = false`
  so its docs do not collide with the `perfcache` library's). It depends on
  `perfcache-server` for `server` and on `perfcache-core` for the protocol. The
  `perfcache` library gains no dependencies. `perfcache-server` keeps its library
  and loses `main.rs` and Tokio's `signal` feature, which move to the CLI.
- **Parsing.** Hand-written, like the server's settings, so there are no new
  dependencies. The first argument names the subcommand. `server` hands every
  later argument to `perfcache_server::Config::from_sources` unchanged. The other
  subcommands take `--flag value` or `--flag=value` anywhere after the
  subcommand, with positional arguments in order, and `--` ends the flags so a key
  may start with `-`. The server's size and duration parsers become public so the
  syntax is the same everywhere (`64Ki`, `500ms`).
- **Shared options.** `--server ADDR` (`PERFCACHE_SERVER`, default
  `127.0.0.1:7470`, the variable the two-tier example already uses), `--http ADDR`
  (`PERFCACHE_HTTP`, default the server's host on port 7471) and `--timeout`
  (`PERFCACHE_TIMEOUT`, default `1s`) for connecting and for each reply. A flag
  wins over its variable.
- **Client.** The client commands use blocking `std::net` sockets with read and
  write timeouts. Replies are read up to the frame limit the server announces in
  its welcome, and `set` refuses a value above the server's value limit before
  sending it, because a frame over the limit closes the connection before the
  server's error can be read. They need no async runtime, and one-shot commands should not
  start the two-tier client's L1, heartbeat and reconnect loop. One connection,
  a `Hello` without invalidations, then one request.
- **Output.** `get` writes the value's bytes to stdout unchanged, with no newline,
  so binary values round-trip through a file. `set KEY [VALUE]` reads the value
  from stdin when VALUE is absent and prints the new version. `del` prints nothing.
  `ping` prints the address and round-trip time. `stats` prints the `/metrics`
  sample lines with the `#` comments removed, so names match the README and
  Prometheus.
- **Exit statuses.** 0 success. 1 key not found (`get`, `del`). 2 invalid usage
  or setting, with the problem on stderr. 3 the server is unreachable, timed out,
  answered with an error, or a bench request failed. `server` keeps its own: 0
  after a drain, 1 if it cannot listen, 2 for an invalid setting.
- **Bench.** `--connections` (4) threads, each on its own connection with
  `--pipeline` (16) requests in flight, for `--duration` (5s), over `--keys`
  (10000) uniformly random keys with `--value-size` (100) byte values and
  `--reads` (90) percent reads. Before the load starts, the first connection
  writes every key, `--pipeline` at a time, so reads hit unless the server evicts. The report shows requests, the rate,
  failed requests, the read hit ratio and latency percentiles, timed from send to
  reply. It is closed-loop, so a stalled server lowers the rate rather than showing
  as latency. The output says so, and the lab benchmark stays the measurement of
  record. A `--value-size` above the server's limit fails before the load starts.
  Error replies count as failed requests, and bench exits 3 after its report. A
  lost connection or a reply that misses the timeout stops every connection and
  exits 3 without a report.
- **Tests.** The process-level server scenarios move to the CLI package and run
  `perfcache server`, because Cargo exposes a binary only to its own package's
  tests. They reuse the server's raw test client through
  `#[path = "../../perfcache-server/tests/common/mod.rs"]` rather than a copy.
  The new client scenarios start an in-process server and run the binary.
- **Recovery.** No state. Renaming the binary breaks only scripts that call
  `perfcache-server`. Nothing is published, and the benchmark compose file and
  script change with it.
