# Design: release workflow

- **Trigger.** Tags matching `v*.*.*` only. `scripts/release-version` requires
  `vX.Y.Z` equal to the workspace version and the chart's `version` and
  `appVersion`, so a tag cannot publish an image the chart does not point to.
- **Image.** A matrix of `ubuntu-24.04` and `ubuntu-24.04-arm` builds each
  platform natively with `docker/build-push-action`, pushes it by digest with
  `provenance: mode=max` and an SBOM from the pinned scanner, and hands the
  digest on. A final job
  joins the digests with `docker buildx imagetools create` under `X.Y.Z` and
  `X.Y`, and signs the index digest with `cosign sign` keylessly. No `latest` tag:
  users pin a version or a digest.
- **Chart.** `helm package` and `helm push` to `oci://ghcr.io/<owner>/charts`,
  then `cosign sign` on the pushed digest.
- **Binaries.** `docker buildx build --target binary --output type=local` runs the
  same pinned Debian 12 build stage, so the binaries need glibc 2.36 or later like
  the image's, with the same toolchain and dependencies. Each is packed with the
  two licence files and gets a SHA-256 file and a keyless `cosign sign-blob`
  bundle.
- **Refusals.** The `check` job fails while the repository is private, so no
  public transparency-log entry names a private repository, and when the tag
  already has a GitHub release, so a re-pushed tag or "Re-run all jobs" cannot
  move a released version; "Re-run failed jobs" on a run that failed before the
  release still works. `scripts/release-version` also compares `Cargo.lock`.
- **Builder and SBOM.** `setup-buildx-action` runs BuildKit v0.35.1 and the SBOM
  uses buildkit-syft-scanner 1.13.0, both by digest. The SBOM lists the runtime
  image's Debian packages, not the Rust crates: syft finds crates in an image
  only in binaries built with cargo-auditable, and scanning the build stage
  added the Rust image's packages without the crates. The crates are pinned by
  `Cargo.lock` in the tagged source and checked by `./check security` before a
  release; embedding them with cargo-auditable is a possible follow-up.
- **Release.** `gh release create --verify-tag` with the six files (two archives,
  their checksums and signature bundles) and notes that
  name the image digest and how to verify it.
- **Hardening.** `permissions: {}` at the top; per job only `contents: read`,
  `packages: write`, `id-token: write` or `contents: write` as needed. Checkout
  without persisted credentials. Actions pinned by full commit SHA with the
  version in a comment, each release at least 7 days old when pinned. Tag text
  reaches scripts only through environment variables.
- **Checks.** `actionlint` (1.7.12, run in a throwaway container directory) on
  the workflow, and a test of `scripts/release-version` with matching and
  mismatching tags. The workflow itself first runs on the first tag.
- **Recovery.** A failed run publishes nothing that a later run under the same
  tag cannot replace, except partial GHCR digests, which are unreferenced and
  harmless. A bad release is withdrawn by deleting its GitHub release and GHCR
  versions; tags are never moved.
