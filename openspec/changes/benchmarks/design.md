# Design: benchmarks

- **Targets** run as containers in the development VM's Docker, pinned by digest,
  with equal `--cpus` and `--memory` limits, on an internal Docker network with no
  outbound access. The harness runs in its own container with its own CPU limit.
  Redis, Valkey and Dragonfly are driven through the `redis` crate, used in
  `perfcache-bench` only.
- **Open-loop load.** Requests are scheduled at a fixed rate and latency is
  measured from the scheduled time, so queueing delay is not hidden (coordinated
  omission). Latencies go into HdrHistogram.
- **Workloads.** Zipf (s = 0.99) over 1,000,000 keys, values 100–1,000 bytes, 95%
  reads. perfcache runs with several simulated application instances so L1 hit
  rates are realistic.
- **Stampede.** A simulated data source with 2 ms per load counts calls. perfcache
  uses `get_or_load`. The other targets use plain cache-aside, the common pattern
  with their clients.
- **Efficiency.** Hit rate per MB of total cache memory. perfcache counts every
  instance's L1 plus L2, so the near cache gets no free memory.
- **Noise.** Wall-clock results on one Mac are noisy. Each run repeats 5 times and
  reports the median and spread. CI does not gate on wall-clock numbers.
- **Output** goes to `.artifacts/bench/` (ignored by Git). A summary of a reviewed
  run is committed to the README with its commit and date.
- **Recovery.** Runs are stateless. A failed or interrupted run is rerun from
  scratch. Containers are removed at the end of every run, including failed ones.
