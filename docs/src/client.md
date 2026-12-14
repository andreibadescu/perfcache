# Two-tier client

`perfcache::Client` puts an L1 in front of the server. Writes go to L2, which
pushes `(key, version)` to every other client, and each client drops older L1
copies. Run the example in the same development container as a server, because
the container publishes no ports. The example is
`crates/perfcache/examples/two_tier.rs`:

```rust
{{#include ../../crates/perfcache/examples/two_tier.rs}}
```

```sh
scripts/dev-vm shell
cargo build --locked --release -p perfcache-cli
target/release/perfcache server 2>/tmp/server.log &
until target/release/perfcache ping >/dev/null 2>&1; do sleep 0.1; done
cargo run --locked -p perfcache --example two_tier
```

```text
B reads hello (from L2, now in B's L1)
B reads hello (from L1)
B reads bonjour after A's write
B loaded profile of user:7; A now reads profile of user:7
ClientMetrics { l1_hits: 1, l1_misses: 3, l2_hits: 2, l2_misses: 1, l2_errors: 0, loader_calls: 1, invalidations: 2, resets: 0, reconnects: 0, connected: true }
```

In the coherence test, a write through one client was visible to the other within
0.4 ms at p99 over 500 writes on the development VM (the target is 5 ms).

When something goes wrong:

| Event | What the client does |
| --- | --- |
| A fetch races a newer write | Returns the fetched value to its caller but does not cache it |
| The server drops this client's invalidations (slow reader) | Receives `RESET` and clears its whole L1 |
| L2 is unreachable | Serves L1 until entries expire; `get_or_load` calls the loader and caches in L1 only; `get` and `set` return `ClientError::Unavailable` |
| L2 stops answering but the socket stays open | A `PING` heartbeat (every second by default) gets no reply, so the client drops the connection and treats it as unreachable |
| L2 comes back, or restarts empty | Reconnects with backoff from 50 ms to 2 s with jitter, clears its whole L1 and counts the reconnect |
| L2 becomes reachable for the first time after the client started during an outage | Clears what it loaded meanwhile, because invalidations sent before it connected never reached it |
| A value is larger than the server accepts | `set` returns `ClientError::Server` with the value-too-large code without sending it; `get_or_load` caches the loaded value in L1 only |
| A key is deleted, even one L2 no longer holds | The server invalidates every other client's copy |

With `refresh_after`, a read of a stale entry returns it at once and starts one
background refresh. The refresh calls the loader and writes the value to L2,
whose invalidation updates every other client. If L2 is unreachable or refuses
the value, the refreshed value replaces the stale one in this client's L1 only,
and the next refresh is due after another `refresh_after`.

The worst-case staleness is the TTL, so choose `time_to_live` with that in mind.
`Client::metrics` returns L1 and L2 hits and misses, loader calls, invalidations,
resets, reconnects and whether a connection is open.
