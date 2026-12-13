# Tasks: OpenSpec CLI in the development environment

## 1. Install

- [ ] 1.1 Pin Node.js 26.15.0 in `scripts/tools.lock` and let `scripts/install-tools` install directory entries
- [ ] 1.2 Generate `devenv/openspec/package.json` and `package-lock.json` for OpenSpec 2.4.1 in the container, and list packages younger than 7 days in `devenv/openspec/EXCEPTIONS`
- [ ] 1.3 Add `scripts/install-openspec`, and use it in `devenv/Dockerfile` and `scripts/vm-provision`; add its inputs to the image hash in `scripts/dev-vm` and to what `scripts/lab` ships

## 2. Validate

- [ ] 2.1 Run strict validation over every change and fix what it finds
- [ ] 2.2 Verify both scenarios and update the README

## Evidence

- BLOCKED | Checks validate the changes with OpenSpec | not run | not implemented yet
- BLOCKED | Malformed change fails the check | not run | not implemented yet
