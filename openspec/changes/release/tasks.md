# Tasks: release workflow

## 1. Versions

- [x] 1.1 Write a failing test for `scripts/release-version`, then the script

## 2. Workflow

- [x] 2.1 Add the `binary` stage to the Dockerfile and the release workflow, and lint it with actionlint

## 3. Docs and verification

- [x] 3.1 Document verifying and cutting a release, run `./check` and the binary stage in the lab, and record the evidence

## 4. Repairs

- [ ] R1 Sign the binaries, add the Cargo.lock step and check, refuse private repositories and released versions, pin the builder and SBOM scanner, scan the build stage for the SBOM, and correct the release docs

## Evidence

- PASS | The release workflow is valid and hardened | actionlint 1.7.12 (release archive checked against its published SHA-256, run from the container's /tmp) on .github/workflows/release.yml at 3ddf3ce, and reading the file | actionlint reports nothing; all 8 action references are pinned by full commit SHA with the version in a comment, each release published more than 7 days before pinning (checkout v7.0.1, setup-buildx v4.4.1, login v4.8.0, build-push v7.4.0, cosign-installer v4.1.4 with cosign v2.6.6, setup-helm v5.1.0 with Helm v4.3.2, upload-artifact v7.0.2, download-artifact v8.0.2); top-level permissions are empty and each job asks only for what it uses (check and binaries contents: read; image packages: write; publish-image and chart packages: write and id-token: write for keyless signing; release contents: write); checkout never persists credentials; the tag reaches shells only as $GITHUB_REF_NAME and matrix and step outputs only through env
- PASS | A tag that does not match the versions is refused | scripts/release-version in the container, and ./check, which now runs it, at 3ddf3ce | v0.1.0 exits 0 with "Tag v0.1.0 matches the workspace and chart versions."; v0.1.1 exits 1 naming the workspace version, the chart version and the chart appVersion; 0.1.0 exits 1 with "Tag 0.1.0 is not vX.Y.Z."; quality refuses v0.1.0.1, v0.0.0, 0.1.0 and v0.1.0-rc1 and fails if any is accepted (written before the script, it failed with "cannot open scripts/release-version"); ./check exit 0 with 163 tests in 19 suites
- PASS | The binary stage exports the release binary | scripts/lab run 3ddf3ce with docker build --target binary --output type=local,dest=out . and a default docker build | out/ holds only perfcache (1,770,160 bytes, mode 755), which prints its usage, links libgcc_s, libm and libc and needs at most GLIBC_2.34 symbols; the default build is still the runtime image, user 65532:65532, entrypoint /usr/local/bin/perfcache, command server, and prints the usage
- PASS | Releases can be verified | target/site/deploy.html and verify.html built by ./check at 3ddf3ce | the Deploy page has "Verify a release" with cosign verify for the image and the chart against the workflow identity and GitHub's OIDC issuer, the provenance and SBOM inspection commands, and the binaries' sha256sum check, and installs the chart from oci://ghcr.io/andreibadescu/charts; Verify and release has "Cut a release": raise the versions, regenerate the manifest, ./flow, scripts/release-version, a signed tag pushed by the owner, gh run watch, making the GHCR packages public after the first release, and how to withdraw a release
