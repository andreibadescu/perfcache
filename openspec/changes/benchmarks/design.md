# Design: benchmarks

- **Targets** run as containers in the lab VM's Docker (`scripts/lab`, on a fresh
  clone of the commit under test), pinned by digest,
  one at a time, each pinned to the same two CPUs (`cpuset`) with the same 2 GiB
  memory limit, on an internal Docker network with no outbound access. The harness
  runs in its own container pinned to three other CPUs. CPU pinning replaced CFS
  quotas (`--cpus`), because a spent quota stalls every thread for the rest of the
  period, which showed up as 8 ms gaps in the load generator.
- Redis, Valkey and Dragonfly are driven by a small pipelined RESP client in
  `perfcache-bench` (GET, SET with PX, INFO). The `redis` crate was dropped: it
  pulled 40 more packages, including a licence outside `deny.toml` and a second
  `syn`. perfcache runs as its release binary on a pinned Ubuntu image, the same
  release as the VM; the `delivery` change adds its own image.
- **Open-loop load.** Requests are scheduled at a fixed rate and latency is
  measured from the scheduled time, so queueing delay is not hidden (coordinated
  omission). Latencies go into HdrHistogram. The generator runs on its own thread
  and spins until each start, because sleeps in the VM overshoot by up to 10 ms.
  The report shows the generator's own start lag at p999, so readers can see the
  floor below which percentiles measure the harness.
- **Workloads.** Zipf (s = 0.99) over 1,000,000 keys, values 100–1,000 bytes, 95%
  reads. perfcache runs with several simulated application instances so L1 hit
  rates are realistic.
- **Stampede.** A simulated data source with 2 ms per load counts calls. perfcache
  uses `get_or_load`. The other targets use plain cache-aside, the common pattern
  with their clients.
- **Efficiency.** Hit rate per MB of total cache memory. perfcache counts every
  instance's L1 plus L2, so the near cache gets no free memory: of each budget, the
  L2 gets 1/2 and each of the 4 L1 caches 1/8. The limits are 512 MiB and 1 GiB,
  because Dragonfly refuses less than 256 MiB per thread. The report shows hit rate
  per configured MiB and per MiB each system reports as used. At both limits the
  RESP servers hold the whole default trace (about 391,000 distinct keys) and reach
  its ceiling, so the result compares memory footprint more than eviction. The
  owner chose to keep the trace and state this in the README.
- **Noise.** Wall-clock results on one Mac are noisy. Each run repeats 5 times and
  reports the median and spread. CI does not gate on wall-clock numbers.
- **Output** goes to `.artifacts/bench/` (ignored by Git). A summary of a reviewed
  run is committed to the README with its commit and date.
- **Recovery.** Runs are stateless. A failed or interrupted run is rerun from
  scratch. Containers are removed at the end of every run, including failed ones.
