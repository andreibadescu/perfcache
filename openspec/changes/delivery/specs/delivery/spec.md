# Delivery

## ADDED Requirements

### Requirement: Hardened container image

The server image SHALL be built for linux/arm64 and linux/amd64 from pinned base
digests, run as a non-root user and need no writable root filesystem.

#### Scenario: Image runs non-root with a read-only filesystem

- **WHEN** the image runs with a read-only root filesystem and all capabilities dropped
- **THEN** the server starts as a non-root user and answers a client ping
- **AND** `./check image` finds no HIGH or CRITICAL issues

### Requirement: Helm chart

The Helm chart SHALL deploy the server with probes, resource limits, a restricted
security context and a metrics port.

#### Scenario: Helm install on kind becomes ready

- **WHEN** the chart is installed on a local kind cluster with `--wait`
- **THEN** the server pod becomes ready and an in-cluster smoke benchmark job succeeds

#### Scenario: Invalid configuration fails the rollout

- **WHEN** the chart is installed with an unparseable memory limit
- **THEN** the server exits with an error naming the setting and `helm install --wait` fails

### Requirement: Observability

The server and client SHALL expose Prometheus metrics for hits, misses, evictions,
invalidations, reconnects and request latency, and the repository SHALL include a
Grafana dashboard for them.

#### Scenario: Metrics reach the dashboard

- **WHEN** the local monitoring stack runs during a benchmark
- **THEN** Prometheus scrapes the server and benchmark clients without errors
- **AND** every panel in the Grafana dashboard shows data
