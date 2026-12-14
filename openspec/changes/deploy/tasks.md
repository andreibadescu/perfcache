# Tasks: container image, Helm chart and plain manifest

## 1. Image

- [x] 1.1 Add the Dockerfile and .dockerignore

## 2. Chart and manifest

- [x] 2.1 Add the chart, the rendered manifest and `scripts/manifests`, and run it from `./check`

## 3. Cluster test

- [x] 3.1 Add `scripts/kind-test` and run it in the lab

## 4. Docs and verification

- [x] 4.1 Write the Deploy page, run `./check`, verify each scenario and record the evidence

## 5. Repairs

- [ ] R1 Match the resources to the tuning formulas and show how to resize them, say the image is not published yet, refuse an empty client list and a drain timeout at or past the grace period, harden the readiness probe and `.dockerignore`, lint the monitoring templates, and make the kind test's negative check as patient as its positive ones

## Evidence

- PASS | Image builds, runs and passes the scan | scripts/lab run b9412ef scripts/kind-test | the image (56.3 MB, from rust:1.100.1-slim-bookworm and gcr.io/distroless/cc-debian13:nonroot, both by digest in the Dockerfile) passed `./check image`: no secrets and no HIGH or CRITICAL vulnerabilities, archive SHA-256 0b0a0c78…deab0 and a CycloneDX SBOM written; its user is 65532:65532, `docker run --entrypoint sh` fails because there is no shell, and `perfcache --help` prints the usage. The first run at 533e49c on cc-debian12 failed the scan on two HIGH findings (libc6 CVE-2026-136270, libssl3 CVE-2026-84782), fixed upstream and absent from cc-debian13
- PASS | Chart and manifest serve clients on Kubernetes | the same run, on a kind 0.33 cluster in the lab VM | `helm install` into namespace chart and `kubectl apply -f deploy/kubernetes/perfcache.yaml` into namespace plain both became ready; each pod runs as 65532 with a read-only root filesystem, capabilities dropped to none and no service account token; CLI pods in each namespace pinged, set and got "hello from chart" and "hello from plain", and read perfcache_requests_total for get and set
- PASS | Other namespaces are kept out | the same run | a CLI pod in namespace other timed out on perfcache.chart:7470 (exit 3) and read /metrics from perfcache.chart:7471
- PASS | A deleted pod drains | the same run | deleting the chart's pod returned after 1 s; its log ended with {"level":"info","message":"all connections drained, exiting"} in JSON; the replacement became ready and answered a ping. Earlier runs at 1414d49 and 12c17a5 showed that `rollout status` does not wait for a replacement after a plain pod deletion, and that kind's network policy controller can take several seconds to admit traffic between two new pods, so the script now waits for the replacement and retries its first connection up to six times
- PASS | A stale manifest fails the check | scripts/manifests in a disposable copy in the container, then ./check | with values.yaml changed and the manifest not regenerated it exits 1 with "deploy/kubernetes/perfcache.yaml is out of date. Regenerate it: scripts/dev-vm run scripts/manifests --write" and a diff; with an invalid chart version, helm lint fails and it exits 1; ./check runs it and passes on the committed tree with 163 tests in 19 suites; `./check security` in the container found 0 misconfigurations in the Dockerfile, the chart templates and the manifest
