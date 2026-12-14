# Tuning guide instead of profiles

## Why

The roadmap proposed `latency`, `balanced` and `memory` profiles, to ship only
if the benchmark showed each does what its name says. The server's one internal
knob, the shard count, does not: at 16, 64 and 256 shards its fixed memory is
12, 48 and 192 KiB, its hit rate at 512 MiB 75.50%, 75.54% and 75.57%, and its
closed-loop throughput the same within run-to-run noise. What does trade
latency against memory is how memory is split and bounded: the server's memory
limit and per-connection limits, and each application's L1 size. Operators need
recommended values and a way to size containers, not names.

## Who benefits

Operators deploying perfcache and developers sizing the two-tier client.

## What changes

- No profiles. A Tuning page gives, for every server setting, the default, when
  to change it and why, with the measurements behind it.
- A worked sizing example: from the working set and the number of connections to
  `--memory-limit`, the container's memory request and limit, and CPU.
- Client guidance: L1 size, TTL, refresh, timeouts, with the measured cost of a
  larger L1 in hit rate per MB.
- A test fails if a server setting is missing from the page.

## Out of scope

Changing any default, and the Helm chart, which will take its defaults from this
page.
