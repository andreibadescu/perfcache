# Verify and release

These sections live in the README, where the working agreement points to them.

{{#include ../../README.md:verify}}

{{#include ../../README.md:release}}

## Cut a release

A `vX.Y.Z` tag runs `.github/workflows/release.yml`, which publishes the image
and chart to GHCR and creates the GitHub release with Linux binaries. Only the
owner pushes tags. The workflow does not check who pushed a tag, so anyone with
write access could release: once the repository is public, protect `v*` tags
with a ruleset. The workflow refuses to run while the repository is private and
refuses a version that already has a release.

1. Raise the version in `Cargo.toml` (`[workspace.package]`) and in
   `deploy/helm/perfcache/Chart.yaml` (`version` and `appVersion`), update
   `Cargo.lock` with `scripts/dev-vm run cargo update --workspace`, and
   regenerate the manifest, whose image tag follows: `scripts/dev-vm run
   scripts/manifests --write`.
2. Take the change through `./flow CHANGE ready SHA security` on a clean lab
   clone, as for any change, and run `scripts/lab run SHA scripts/kind-test`,
   which scans the image built from the same pinned base images.
3. Check the tag: `scripts/dev-vm run scripts/release-version vX.Y.Z`.
4. Tag the verified commit with a signed tag and push the tag:
   `git tag -s vX.Y.Z -m "perfcache X.Y.Z" SHA` and `git push origin vX.Y.Z`.
5. Follow the run with `gh run watch`. The workflow refuses a tag that does not
   match the versions and publishes nothing before the tests pass. If a later
   job fails for an outside reason, the image may already be published: use
   "Re-run failed jobs" on the same run within 7 days, while its artifacts are
   kept. A fix in the code needs a new patch version, because a re-run builds
   the tagged commit.
6. Check that the `perfcache` and `charts/perfcache` packages are public, on
   each package's page under your account's packages. Pushed by this public
   repository's workflow, they took its visibility for v0.1.0; a package created
   while the repository was private would need making public by hand, which
   cannot be undone.
7. Verify the release as described on [Deploy](deploy.md#verify-a-release).

To withdraw a release, delete the GitHub release and the GHCR versions. Never
move or reuse a tag; release a new patch version instead.
