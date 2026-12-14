# Security policy

## Status

perfcache has **no authentication and no TLS**. Anyone who can reach the client
port (7470) can read, overwrite and delete every key and receive every
invalidation. The HTTP port (7471) serves health checks and metrics, not data.
The server listens on all interfaces by default, so run it only where trusted
clients alone can reach it: a private network, loopback, or a Kubernetes
namespace with a NetworkPolicy. The Helm chart and manifest create one by
default that admits only pods in the same namespace. See the
[trust model](docs/src/server.md#trust-model).

Within that scope the server bounds what one client can cost it: each connection's
memory, the number of connections, the time to finish the handshake and the
size of every frame are capped, and keys are placed with a hash seeded at random
on every start. The container runs as a non-root user with a read-only root
filesystem and no shell. Images are scanned with Trivy before release, and
releases are signed with cosign and carry provenance and an SBOM. Dependencies
are pinned, at least 7 days old and checked for advisories and licences, and
GitHub Actions are pinned by commit SHA.

## Supported versions

Only the latest release receives fixes.

## Reporting a vulnerability

Please report vulnerabilities privately through GitHub's
[private vulnerability reporting](https://github.com/andreibadescu/perfcache/security/advisories/new),
not in a public issue. Include the version, a description and the steps to
reproduce it. You can expect an answer within a week.
