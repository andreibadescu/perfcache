# Delivery

Fourth of four changes for perfcache v1. It depends on `l2-server-and-coherence`.

## Why

A cache is only useful when it can be deployed, observed and operated. A hardened
image, a Helm chart tested on Kubernetes, metrics with a dashboard and CI show the
operations side of the project.

## Who benefits

- Operators deploying perfcache on Kubernetes.
- Hiring managers for DevOps roles, who can see the image, chart, dashboard and
  pipeline working from a clean checkout.

## What changes

- A multi-architecture server image on pinned digests, non-root, distroless.
- A Helm chart with probes, limits, a restricted security context, an optional
  ServiceMonitor and a smoke-benchmark Job, tested on kind.
- A local Prometheus and Grafana stack with a dashboard.
- A GitHub Actions workflow running the same checks.

## Observable outcome

`scripts/kind-e2e` creates a kind cluster in the development VM, installs the chart
with `--wait` and runs the smoke Job. The Grafana dashboard shows live data during a
benchmark.

## Out of scope

Deploying to a remote cluster, Flux, sharded or replicated topologies, TLS and
authentication. Running the CI workflow needs the repository pushed, which needs
separate approval.
