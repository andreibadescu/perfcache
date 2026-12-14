# deployment Specification

## Purpose

How perfcache is packaged and deployed: a non-root container image from pinned bases that passes the image scan, and a Helm chart with a plain manifest rendered from it, secure by default, sized by the tuning guide, and checked on a kind cluster.

## Requirements

### Requirement: Container image

The project SHALL build a container image that runs `perfcache server` as a
non-root user from pinned base images, and the image SHALL pass the image scan.

#### Scenario: Image builds, runs and passes the scan

- **WHEN** the image is built from a clean checkout in the lab and `./check image` scans its archive
- **THEN** the scan passes and writes an SBOM, the image runs `perfcache server` as uid 65532 with no shell, `perfcache --help` works, and both base images are pinned by digest

### Requirement: Helm chart and plain manifest

The project SHALL provide a Helm chart and a plain manifest rendered from it that
deploy a working, secure, gracefully draining server.

#### Scenario: Chart and manifest serve clients on Kubernetes

- **WHEN** the chart is installed in one namespace and the manifest applied in another on a kind cluster
- **THEN** both pods become ready with a read-only root filesystem, a non-root user and no capabilities, and a CLI pod in each namespace can ping, set, get and read the metrics

#### Scenario: Other namespaces are kept out

- **WHEN** a CLI pod in a third namespace connects to the client port
- **THEN** the NetworkPolicy blocks it, while the HTTP port stays reachable

#### Scenario: A deleted pod drains

- **WHEN** the server pod is deleted
- **THEN** it logs the drain as JSON and exits within its grace period, and the Deployment starts a replacement that becomes ready

#### Scenario: A stale manifest fails the check

- **WHEN** the chart changes and the committed manifest is not regenerated, or the chart does not lint
- **THEN** `./check` fails and says how to regenerate the manifest
