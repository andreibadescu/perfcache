# Tasks: strictest compiler and lint settings

## 1. Settings

- [x] 1.1 Add the workspace lints, `clippy.toml` and `rustfmt.toml`

## 2. Findings

- [x] 2.1 Fix every finding in code, with `#[expect(..., reason)]` only where a lint is wrong for a line
- [x] 2.2 Confirm tests and the benchmark are unchanged, and verify both scenarios

## Evidence

- PASS | Strict lints pass | scripts/dev-vm run ./check at 8bded44 with the new workspace lints, clippy.toml and rustfmt.toml | exit 0: formatting, the strict lint set, build and 121 tests in 18 suites pass with no warnings. The settings first raised about 350 findings (210 after choosing the selected nursery and restriction lints); all are fixed in code except documented #[expect]s: bounded casts in core, statistics casts in the benchmark harness, unwrap in test helpers, and four long functions marked for the lean-refactor change. Among the fixes: 64 KiB stack buffers held in async test futures, a lock guard held through an if-let in the RESP client, and unwraps that clippy --fix itself had inserted for checked subtraction. A quick benchmark at 8bded44 ran all 12 suite runs with no failures or errors
- PASS | A strict lint violation fails the check | in a disposable clone, a public function in perfcache-core that calls unwrap() on a parse, then ./check | exit 101 with "used `unwrap()` on a `Result` value" (clippy::unwrap_used) and, from pedantic, "docs for function which may panic missing `# Panics` section"
