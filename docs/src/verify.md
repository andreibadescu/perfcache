# Verify and release

These sections live in the README, where the working agreement points to them.

{{#include ../../README.md:verify}}

{{#include ../../README.md:release}}

## Cut a release

A `vX.Y.Z` tag runs `.github/workflows/release.yml`, which publishes the image
and chart to GHCR and creates the GitHub release with Linux binaries. Only the
owner pushes tags.

1. Raise the version in `Cargo.toml` (`[workspace.package]`) and in
   `deploy/helm/perfcache/Chart.yaml` (`version` and `appVersion`), then
   regenerate the manifest, whose image tag follows: `scripts/dev-vm run
   scripts/manifests --write`.
2. Take the change through `./flow CHANGE ready SHA security` on a clean lab
   clone, as for any change.
3. Check the tag: `scripts/dev-vm run scripts/release-version vX.Y.Z`.
4. Tag the verified commit with a signed tag and push the tag:
   `git tag -s vX.Y.Z -m "perfcache X.Y.Z" SHA` and `git push origin vX.Y.Z`.
5. Follow the run with `gh run watch`. The workflow refuses a tag that does not
   match the versions and publishes nothing before the tests pass.
6. After the first release, make the `perfcache` and `charts/perfcache`
   packages public in the repository's GitHub package settings; GHCR creates
   them private.
7. Verify the release as described on [Deploy](deploy.md#verify-a-release).

To withdraw a release, delete the GitHub release and the GHCR versions. Never
move or reuse a tag; release a new patch version instead.
