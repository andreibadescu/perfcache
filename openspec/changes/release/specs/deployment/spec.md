# Deployment

## ADDED Requirements

### Requirement: Signed releases from tags

A `vX.Y.Z` tag SHALL produce a multi-arch image, a chart and binaries on GHCR and
GitHub, signed through the workflow's OIDC identity, and SHALL publish nothing if
the tag does not match the project's versions.

#### Scenario: The release workflow is valid and hardened

- **WHEN** the workflow is linted and read
- **THEN** actionlint reports nothing, every action is pinned by commit SHA, no job has more permissions than it uses, and tag text reaches shells only through environment variables

#### Scenario: A tag that does not match the versions is refused

- **WHEN** `scripts/release-version` runs with a tag that differs from the workspace or chart version, or is not `vX.Y.Z`
- **THEN** it exits 1 naming the mismatch, and it exits 0 for the matching tag

#### Scenario: The binary stage exports the release binary

- **WHEN** the Dockerfile's `binary` stage is built with a local output in the lab
- **THEN** the output holds one `perfcache` executable that runs `--help`, and the default build still produces the runtime image

#### Scenario: Releases can be verified

- **WHEN** a reader opens the Deploy page
- **THEN** it shows how to verify the image's and chart's signatures and the binaries' checksums, and the Verify and release page shows how to cut a release
