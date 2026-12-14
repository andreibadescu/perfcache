# API reference

Built by `scripts/docs` with `cargo doc` from the library crates' doc comments:

- [`perfcache`](api/perfcache/index.html): the L1 cache and the two-tier client
- [`perfcache_core`](api/perfcache_core/index.html): the W-TinyLFU policy, frequency sketch, slot hashing and wire protocol
- [`perfcache_server`](api/perfcache_server/index.html): the L2 server, its settings, store and metrics

The `perfcache` command and the benchmark harness are binaries with no public API.
See [Command line](cli.md) and [Benchmarks](benchmarks.md).
