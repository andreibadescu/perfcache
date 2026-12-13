# Tasks: OpenSpec CLI in the development environment

## 1. Install

- [x] 1.1 Pin Node.js 26.15.0 in `scripts/tools.lock` and let `scripts/install-tools` install directory entries
- [x] 1.2 Generate `devenv/openspec/package.json` and `package-lock.json` for OpenSpec 2.4.1 in the container, and list packages younger than 7 days in `devenv/openspec/EXCEPTIONS`
- [x] 1.3 Add `scripts/install-openspec`, and use it in `devenv/Dockerfile` and `scripts/vm-provision`; add its inputs to the image hash in `scripts/dev-vm` and to what `scripts/lab` ships

## 2. Validate

- [x] 2.1 Run strict validation over every change and fix what it finds
- [x] 2.2 Verify both scenarios and update the README

## Repairs

- [x] R1 Override OpenSpec's transitive `tar` 7.5.24, which has 21 HIGH advisories fixed in 8.x, with `tar` 8.1.3, so `./check security` passes

## Evidence

- PASS | Checks validate the changes with OpenSpec | scripts/dev-vm run ./check security at 02652d0; scripts/lab run 02652d0 with openspec --version, node --version and ./check security in a fresh lab VM | both exit 0; both print OpenSpec results for all 7 changes, "Totals: 7 passed, 0 failed", and no "OpenSpec CLI unavailable"; openspec 2.4.1 and node v26.15.0 in the container and in the lab; 109 tests in 18 suites, no warnings; Trivy finds 0 HIGH or CRITICAL in Cargo.lock and devenv/openspec/package-lock.json
- PASS | Malformed change fails the check | in a disposable clone of 02652d0, a change "broken" whose ADDED requirement has no scenario, then scripts/dev-vm run ./check there | exit 1 with "ADDED \"Untested behavior\" must include at least one scenario" and "Totals: 7 passed, 1 failed"; no Rust build or tests ran, because validation comes first
- PASS | R1 | final ./flow openspec-cli ready ffee124 security in the lab failed: Trivy reported 21 HIGH advisories in tar 7.5.24, pulled in by skills (^7.5.22), all fixed in 8.x. package.json now overrides tar to 8.1.3 (published 2026-12-05); lockfile regenerated in the container | tar 8.1.3 locked, 61 packages all from registry.npmjs.org with integrity, no install scripts; publish dates rechecked, still only openspec 2.4.1 and brace-expansion 5.1.4 under 7 days; ./check security passes in the container and the lab with 0 npm findings; openspec validate and the malformed-change failure still work
