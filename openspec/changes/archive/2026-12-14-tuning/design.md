# Design: tuning guide

- **Decision.** Profiles bundle settings under a name. The lab run at a0c5ee1
  measured the only server setting that a latency or memory profile could
  reasonably vary, the shard count, and found no effect worth a name (numbers in
  the proposal and the evidence). Its open-loop latency runs at 64 and 256 shards
  were disturbed by the load generator itself (start lag of 2 and 5 ms at p999),
  so latency is not claimed either way; the closed-loop `perfcache bench` runs
  were not disturbed and agree within noise. The settings that matter differ by
  deployment, so a page that explains them serves better than presets.
- **Sizing.** Built on the memory bound documented on the server page, with the
  typical case (idle connections cost tens of KiB) beside the worst case, and
  allocator headroom.
- **Check.** A test reads `perfcache server --help` and requires every `--flag`
  to appear on the page, so a new setting cannot go unexplained.
- **Recovery.** Documentation only.
