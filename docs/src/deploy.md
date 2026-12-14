# Deploy

perfcache runs as one server per cache. v1 has no clustering, so run a single
replica; two replicas would be two separate caches. Any restart, such as an
upgrade, a values change or a node drain, empties the cache for the moment the
pod is replaced, and clients clear their L1 when they reconnect.

The chart and manifest refer to `ghcr.io/andreibadescu/perfcache`, where
[releases](#verify-a-release) publish it. Before the first release, or to run
your own build, build the image, push it to your registry and set
`image.repository` and `image.tag` (or `image.digest`), or edit the image in the
manifest; on kind, `kind load docker-image` it.

## Container image

The `Dockerfile` at the repository root builds the release binary on Debian 12
and runs it on `gcr.io/distroless/cc-debian13:nonroot`: no shell, no package
manager, user 65532. Both base images are pinned by digest and are multi-arch, so the same file
builds `linux/amd64` and `linux/arm64`.

```sh
docker build --build-arg REVISION=$(git rev-parse HEAD) -t perfcache .
docker run --rm -p 7470:7470 -p 7471:7471 perfcache
```

The image's entry point is `perfcache` and its default command `server`, so
settings go in as flags or `PERFCACHE_*` variables, and the same image runs the
CLI: `docker run --rm perfcache ping --server HOST:7470`. Ports: 7470 for clients,
7471 for health and metrics.

## Helm

The chart is in `deploy/helm/perfcache`:

```sh
helm install perfcache deploy/helm/perfcache --namespace cache --create-namespace
```

Each release also publishes it to GHCR, so you can install it from there instead:

```sh
helm install perfcache oci://ghcr.io/andreibadescu/charts/perfcache --version 0.1.1 \
  --namespace cache --create-namespace
```

It creates a Deployment with one replica and the `Recreate` strategy, a Service
for both ports, and a NetworkPolicy. The pod runs as a non-root user with a
read-only root filesystem, no capabilities, the runtime's seccomp profile and no
service account token. Kubernetes takes a terminating pod out of the Service at
once, `/readyz` reports a draining server as not ready, and the grace period
(30 s) exceeds the drain timeout (20 s).

| Value | Default | Meaning |
| --- | --- | --- |
| `image.repository`, `image.tag`, `image.digest` | `ghcr.io/andreibadescu/perfcache`, the chart's app version, none | The image; a digest pins it |
| `server.memoryLimit` | `256Mi` | `--memory-limit` |
| `server.maxConnections` | `128` | `--max-connections` |
| `server.maxFrame` | `2Mi` | `--max-frame` |
| `server.maxValueSize` | `1Mi` | `--max-value-size` |
| `server.invalidationQueue` | `10000` | `--invalidation-queue` |
| `server.shards` | `64` | `--shards` |
| `server.drainTimeout` | `20s` | `--drain-timeout`; keep it below `terminationGracePeriodSeconds` |
| `server.handshakeTimeout` | `10s` | `--handshake-timeout` |
| `server.logFormat` | `json` | `--log-format` |
| `server.extraEnv` | none | More environment variables |
| `resources` | requests and limits 2 CPUs; memory request 516 MiB, limit 1320 MiB | Sized for the default server values, see below |
| `terminationGracePeriodSeconds` | `30` | Time Kubernetes waits after SIGTERM |
| `service.type`, `service.port`, `service.httpPort` | `ClusterIP`, `7470`, `7471` | The Service |
| `networkPolicy.enabled` | `true` | Create the NetworkPolicy |
| `networkPolicy.clients` | every pod in the namespace | NetworkPolicy peers allowed on the client port; the chart refuses an empty list, which would admit every source |
| `networkPolicy.http` | every source | Peers allowed on the health and metrics port |
| `serviceMonitor.enabled`, `.interval`, `.labels` | off, `30s`, none | A Prometheus Operator ServiceMonitor |
| `prometheusRule.enabled`, `.labels` | off, none | The alerts from [Observability](observability.md) as a PrometheusRule |
| `podLabels`, `podAnnotations`, `nodeSelector`, `tolerations`, `affinity` | none | Pod placement and metadata |

The resources follow [Tuning](tuning.md#sizing-a-deployment): the memory request
is twice the 256 MiB of entries plus 128 idle connections at 32 KiB, 516 MiB, and
the limit the worst case, `2 × 256 MiB + 128 × 6.3125 MiB` = 1320 MiB at 2 MiB
frames and 1 MiB values. Two whole CPUs give the server two worker threads.
Change the resources whenever you change the server values. For 1 GiB of entries:

```yaml
server:
  memoryLimit: 1Gi
resources:
  requests:
    memory: 2052Mi  # 2 × 1024 MiB + 128 × 32 KiB
  limits:
    memory: 2856Mi  # 2 × 1024 MiB + 128 × 6.3125 MiB
```

The chart refuses a `server.drainTimeout` that is not below
`terminationGracePeriodSeconds`. The NetworkPolicy matters because the server has no
authentication ([trust model](server.md#trust-model)): list your application's
pods or namespaces in `networkPolicy.clients`, for example

```yaml
networkPolicy:
  clients:
    - namespaceSelector:
        matchLabels:
          kubernetes.io/metadata.name: shop
```

The policy needs a network plugin that enforces NetworkPolicy.

## kubectl

`deploy/kubernetes/perfcache.yaml` is the chart rendered with its defaults, for
clusters without Helm. It sets no namespace, so it goes to the current one:

```sh
kubectl create namespace cache
kubectl --namespace cache apply -f deploy/kubernetes/perfcache.yaml
```

Edit a copy to change settings, or render your own with `helm template
perfcache deploy/helm/perfcache -f my-values.yaml`, with values such as the
example above.
`./check` fails if the committed file no longer matches the chart; regenerate it
with `scripts/dev-vm run scripts/manifests --write`.

## Checked on a cluster

`scripts/lab run HEAD scripts/kind-test` builds and scans the image, starts a kind
cluster in the lab VM, installs the chart in one namespace and applies the
manifest in another, and uses each server with the CLI from inside the cluster.
It also checks that a pod in a third namespace cannot reach the client port, and
that deleting the server pod drains it and brings up a replacement.

Clients connect to the Service: `perfcache.cache.svc:7470` from another namespace
the NetworkPolicy admits, or `perfcache:7470` from the same one. To check a fresh
install from inside the namespace, wait for the server: kube-proxy can take a
moment to route a new Service.

```sh
kubectl --namespace cache run perfcache-cli --rm -it --restart=Never \
  --image=ghcr.io/andreibadescu/perfcache:0.1.1 -- ping --server perfcache:7470 --wait 30s
```

## Verify a release

Each release is built by `.github/workflows/release.yml` from a version tag. The
image (linux/amd64 and linux/arm64), the chart and the binaries are signed with
cosign through the workflow's GitHub identity, and the image carries build
provenance and an SBOM of its Debian packages (the Rust crates are pinned by
`Cargo.lock` in the tagged source):

```sh
identity='^https://github.com/andreibadescu/perfcache/\.github/workflows/release\.yml@refs/tags/v'
issuer=https://token.actions.githubusercontent.com
cosign verify ghcr.io/andreibadescu/perfcache:0.1.1 \
  --certificate-identity-regexp "$identity" --certificate-oidc-issuer "$issuer"
cosign verify ghcr.io/andreibadescu/charts/perfcache:0.1.1 \
  --certificate-identity-regexp "$identity" --certificate-oidc-issuer "$issuer"
docker buildx imagetools inspect ghcr.io/andreibadescu/perfcache:0.1.1 --format '{{ json .Provenance }}'
docker buildx imagetools inspect ghcr.io/andreibadescu/perfcache:0.1.1 --format '{{ json .SBOM }}'
```

The release notes name the image's digest; pin it with `image.digest`. The
binaries on the GitHub release come from the image's build stage and need glibc
2.36 or later. Each has a SHA-256 file and a cosign bundle:

```sh
file=perfcache-0.1.1-x86_64-linux-gnu.tar.gz
sha256sum -c "$file.sha256"
cosign verify-blob "$file" --bundle "$file.sigstore.json" \
  --certificate-identity-regexp "$identity" --certificate-oidc-issuer "$issuer"
```
