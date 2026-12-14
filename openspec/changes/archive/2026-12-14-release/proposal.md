# Release workflow

## Why

The image, chart and binaries exist only as local builds. Publishing them by hand
is slow and leaves users nothing to verify. The owner chose GitHub Actions and
GHCR, so a release can be built on native amd64 and arm64 runners, signed without
long-lived keys and verified by anyone.

## Who benefits

Users, who get a multi-arch image, a chart and binaries with signatures,
provenance and an SBOM; the owner, who releases by pushing a signed tag.

## What changes

- `.github/workflows/release.yml`, on a `vX.Y.Z` tag: checks the tag against the
  crate and chart versions and runs the tests; builds the image on an amd64 and an
  arm64 runner with provenance and an SBOM, joins them into one multi-arch image on
  GHCR and signs it with cosign through GitHub's OIDC identity; packages the chart,
  pushes it to GHCR as an OCI artifact and signs it; builds the Linux binaries for
  both architectures in the image's build stage and signs them; and creates the
  GitHub release with the binaries, their checksums and signature bundles. It
  refuses to run while the repository is private or for a version already
  released.
- Every action is pinned by commit, each job has only the permissions it needs, and
  no tag-controlled text reaches a shell unquoted.
- `scripts/release-version` checks a tag against the versions; the workflow and
  the owner both run it.
- The Dockerfile gains a `binary` stage that exports just the binary.
- The Deploy page explains how to verify a release, and Verify and release how to
  cut one.

## Out of scope

Cutting the first release, which needs the repository public and the owner's
approval; a crates.io release; other platforms.
