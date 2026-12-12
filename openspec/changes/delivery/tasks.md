# Tasks: delivery

## 1. Image

- [ ] 1.1 Multi-architecture Dockerfile on pinned digests, non-root, distroless

## 2. Kubernetes

- [ ] 2.1 Helm chart with probes, limits, security context, ServiceMonitor and smoke Job
- [ ] 2.2 `scripts/kind-e2e` to create a kind cluster, load the image, install with `--wait`, run the smoke Job and clean up

## 3. Observability and CI

- [ ] 3.1 Local Prometheus and Grafana with the dashboard
- [ ] 3.2 GitHub Actions workflow pinned by commit SHA, checked with actionlint

## 4. Documentation

- [ ] 4.1 Document the image, chart, kind test, dashboard and release steps in the README

## Evidence

- BLOCKED | Image runs non-root with a read-only filesystem | not run | not implemented yet
- BLOCKED | Helm install on kind becomes ready | not run | not implemented yet
- BLOCKED | Invalid configuration fails the rollout | not run | not implemented yet
- BLOCKED | Metrics reach the dashboard | not run | not implemented yet
