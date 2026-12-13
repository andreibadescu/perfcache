# Design: finish v1

- **Scope.** `openspec/changes/delivery/` is removed; Git keeps it for a later
  release. The server keeps its `/metrics`, `/healthz` and `/readyz` endpoints,
  which exist and are tested.
- **Request errors.** Killing the target during a latency run showed the real gap:
  the harness counted 20,000 failed requests, wrote them as a result with zero
  throughput, and the report listed no failure. A latency run with any failed
  request is now an error, so the harness writes a failed result naming how many
  requests failed and exits non-zero. Healthy runs have no failed requests.
- **Harness crash.** After `perfcache-bench run` exits non-zero, `scripts/bench`
  checks for the suite's JSON. If it is missing it writes a failed result with
  `perfcache-bench failed` and the harness exit status, so the report lists the
  suite under failed targets and the run exits non-zero.
- **Lab lock.** `scripts/lab run` creates the folder `$COLIMA_HOME/perfcache-lab.lock`
  with `mkdir`, which is atomic, before it touches the VM, and removes it when the
  run ends. A second run finds it and exits 2 naming the folder. A lock left by a
  killed run is removed by hand; the message says so.
- **Recovery.** Nothing stateful changes.
