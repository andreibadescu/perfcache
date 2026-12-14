# Container image, Helm chart and plain manifest

## Why

perfcache can only be run from a source build. Operators expect a container
image, a Helm chart with documented values, and a plain manifest they can apply
with `kubectl`, all secure by default and sized by the tuning guide.

## Who benefits

Operators running perfcache on Kubernetes or any container runtime.

## What changes

- A `Dockerfile` builds a small image: the release `perfcache` binary on a
  distroless base, both base images pinned by digest, running as a non-root user
  with no shell.
- A Helm chart in `deploy/helm/perfcache`: a Deployment with health probes and a
  graceful drain, a Service, a NetworkPolicy that admits clients from the same
  namespace by default, optional ServiceMonitor and PrometheusRule, restricted
  security settings, and values for every server setting but the listen
  addresses, whose ports are fixed, with defaults from the tuning guide.
- `deploy/kubernetes/perfcache.yaml`, rendered from the chart, for
  `kubectl apply`. `./check` lints the chart and fails if the manifest is out of
  date.
- `scripts/kind-test`, run in the lab VM: builds and scans the image, installs
  the chart and applies the manifest on a kind cluster, and exercises them with
  the CLI from inside the cluster.
- A Deploy page in the documentation.

## Out of scope

Publishing the image and chart, and the release workflow (next change);
clustering and replicas, which v1 does not support.
