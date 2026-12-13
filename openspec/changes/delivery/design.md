# Design: delivery

- **Image:** a multi-stage build on pinned digests, a static musl binary, a
  distroless static base, user 65532, built with `docker buildx` for arm64 and
  amd64. `./check image` scans each archive and writes its SBOM.
- **Helm chart:** a Deployment with 1 replica, a Service for data and metrics,
  liveness and readiness probes, requests and limits, `runAsNonRoot`,
  `readOnlyRootFilesystem`, all capabilities dropped, an optional ServiceMonitor,
  and a smoke-benchmark Job used by the kind test.
- **Configuration** is passed to the server as flags and environment variables.
  The server validates them at start, so an invalid value fails the pod and
  `helm install --wait`.
- **Docker work** (image builds, kind, Prometheus and Grafana) runs in the lab VM
  through `scripts/lab`, on a fresh clone of the commit under test. The development
  container has no Docker socket.
- **kind:** `scripts/kind-e2e` creates the
  cluster, loads the image, installs the chart, runs the smoke Job and deletes the
  cluster at the end, including after failures.
- **Monitoring:** Prometheus and Grafana run as containers in the lab VM with
  pinned digests. The dashboard JSON is committed and provisioned automatically.
  Ports reach the host only through an explicit forward list in `scripts/lab`,
  which starts empty.
- **CI:** a GitHub Actions workflow runs `./quality`, `cargo deny`, an image build
  with a Trivy scan, the kind install with the smoke Job and a short benchmark
  smoke run. Actions are pinned by commit SHA. It is checked locally with
  actionlint and runs only after an approved push.
- **Recovery:** the server keeps no state on disk. A pod restart starts with an
  empty cache and clients reconnect and clear L1, as designed in
  `l2-server-and-coherence`. Rollback is `helm rollback` to the previous revision.
