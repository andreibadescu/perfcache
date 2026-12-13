# Tasks: one `perfcache` command

## 1. Binary

- [ ] 1.1 Write the CLI scenarios as failing tests in a new `crates/perfcache-cli` package and move the process-level server tests there
- [ ] 1.2 Move the server's `main` into `perfcache server` and remove the `perfcache-server` binary

## 2. Commands

- [ ] 2.1 Add the option parser, help and exit statuses
- [ ] 2.2 Add `get`, `set`, `del` and `ping` over a blocking connection, and `stats` over HTTP
- [ ] 2.3 Add `bench`

## 3. Integration

- [ ] 3.1 Start perfcache through `perfcache server` in `scripts/bench` and `bench/compose.yaml`
- [ ] 3.2 Document the command in the README and update references to `perfcache-server`

## 4. Verification

- [ ] 4.1 Run `./check` in the development container and verify each scenario
- [ ] 4.2 Run a quick perfcache benchmark and `perfcache bench` in the lab VM, and record the evidence

## Evidence
