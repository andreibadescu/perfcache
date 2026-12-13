# Tasks: OpenSpec CLI in the development environment

## 1. Install

- [x] 1.1 Pin Node.js 26.15.0 in `scripts/tools.lock` and let `scripts/install-tools` install directory entries
- [x] 1.2 Generate `devenv/openspec/package.json` and `package-lock.json` for OpenSpec 2.4.1 in the container, and list packages younger than 7 days in `devenv/openspec/EXCEPTIONS`
- [x] 1.3 Add `scripts/install-openspec`, and use it in `devenv/Dockerfile` and `scripts/vm-provision`; add its inputs to the image hash in `scripts/dev-vm` and to what `scripts/lab` ships

## 2. Validate

- [x] 2.1 Run strict validation over every change and fix what it finds
- [x] 2.2 Verify both scenarios and update the README

## Repairs

- [ ] R1 Override OpenSpec's transitive `tar` 7.5.24, which has 21 HIGH advisories fixed in 8.x, with `tar` 8.1.3, so `./check security` passes

## Evidence

- PASS | Checks validate the changes with OpenSpec | scripts/dev-vm run ./check at f31159c; scripts/lab run f31159c with openspec --version, node --version and ./check in a fresh lab VM | both exit 0; both print "openspec validate" results for all 7 changes, "Totals: 7 passed, 0 failed", and no "OpenSpec CLI unavailable"; openspec 2.4.1 and node v26.15.0 in the container and in the lab; 109 tests in 18 suites, no warnings
- PASS | Malformed change fails the check | in a disposable clone, a change "broken" whose ADDED requirement has no scenario, then scripts/dev-vm run ./check there (4298748) | exit 1 with "ADDED \"Untested behavior\" must include at least one scenario" and "Totals: 6 passed, 1 failed"; no Rust build or tests ran, because validation comes first; ./check style, which skips OpenSpec, still exits 0
