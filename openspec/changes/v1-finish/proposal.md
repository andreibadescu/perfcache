# Finish v1

## Why

The owner cut v1 down to a tool that works: the L1 cache, the L2 server, the
two-tier client and the benchmarks. Packaging and operations (container image,
Helm chart, Prometheus and Grafana stack, CI) wait until distribution matters.
Three gaps found in review must close before v1 is called done.

## Who benefits

- The owner, who gets a finished v1 without the delivery work.
- Anyone rerunning the benchmarks, who can trust that a crashed suite shows up.

## What changes

- The `delivery` change is dropped from v1 and the README stops promising an
  image, a chart, a dashboard and CI.
- A latency run with failed requests is reported as failed rather than as a
  latency, and `scripts/bench` marks a suite failed when the harness exits without
  writing a result, for example after a crash.
- `scripts/lab` refuses to start while another lab run holds its lock.
- Evidence in `dev-env-and-l1` stops naming the owner's home path and LAN addresses.

## Observable outcome

The README describes only what v1 ships. A target killed during a run appears as
failed in the report and the run exits non-zero. A second `scripts/lab run`
started during the first exits 2 and leaves the first untouched.

## Out of scope

Everything in the old `delivery` change: image, Helm chart, kind test, metrics
stack, dashboard and CI.
