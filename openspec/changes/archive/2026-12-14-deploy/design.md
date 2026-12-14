# Design: image, chart and manifest

- **Image.** Build stage `rust:1.100.1-slim-bookworm`, runtime
  `gcr.io/distroless/cc-debian13:nonroot` (the Debian 12 variant carried two HIGH
  findings fixed upstream; a binary built against Debian 12's glibc runs on
  Debian 13's), both by digest (multi-arch indexes, so
  the same Dockerfile builds amd64 and arm64). glibc rather than a static musl
  binary, because musl's allocator is slow for an allocation-heavy server. The
  build sets `RUSTUP_TOOLCHAIN` to the image's toolchain so `rust-toolchain.toml`
  does not download lint components. `ENTRYPOINT ["perfcache"]`, `CMD ["server"]`,
  user 65532, ports 7470 and 7471, OCI labels for source, licence and revision.
  `.dockerignore` keeps `target/`, `.git`, `.artifacts` and private inputs out of
  the context.
- **Chart.** One replica: v1 has no clustering, and two replicas would be two
  separate caches. Strategy `Recreate`, so a rollout never runs two at once. The
  server's settings come from environment variables rendered from values. The pod
  gets `readOnlyRootFilesystem`, `runAsNonRoot`, all capabilities dropped,
  `seccompProfile: RuntimeDefault` and no service account token. Readiness is
  `/readyz`, so a draining pod leaves the Service; liveness is `/healthz`.
  `terminationGracePeriodSeconds` exceeds the drain timeout. Resources follow the
  tuning guide for the default values (256 MiB of entries, 128 connections,
  2 MiB frames): the request is twice the entries plus 32 KiB per idle connection
  (516 MiB), the limit the worst case (1320 MiB), and two whole CPUs. The chart
  fails on an empty client list and on a drain timeout not below the grace
  period. `log-format` is `json`. Templates set no namespace, so the
  rendered manifest applies to the current namespace.
- **NetworkPolicy.** On by default, because the server has no authentication:
  the client port admits pods of the same namespace (configurable selectors), the
  HTTP port any namespace, for probes and Prometheus.
- **Monitoring.** `ServiceMonitor` and `PrometheusRule` behind values, off by
  default because they need the Prometheus Operator's CRDs. The rules are the
  three alerts from the Observability page.
- **Manifest check.** `scripts/manifests` runs `helm lint` and compares
  `helm template` with the committed manifest; `./check` runs it, and
  `scripts/manifests --write` regenerates it.
- **kind test.** In the lab VM: `docker build`, `./check image` on the saved
  archive (scan and SBOM), a kind cluster with the pinned node image of kind
  0.33, `helm install` into one namespace and `kubectl apply` into another, then
  CLI pods: `ping`, `set`, `get`, `stats`, a client from a third namespace that
  the NetworkPolicy keeps out, and a pod deletion that must drain. The cluster is
  deleted at the end.
- **Recovery.** No state. The cache is empty after any restart, as documented.
