# Strictest compiler and lint settings

## Why

The owner wants perfcache held to production standards before distribution.
`./check` denies warnings, but only for rustc's defaults and Clippy's default
groups. Stricter lints catch real problems the defaults miss: silent numeric
truncation, `unwrap` in library code, 64 KiB arrays held inside async futures,
`pub` items that are not reachable, and lock guards held longer than needed.

## Who benefits

- The owner and future contributors: one strict, documented standard that
  `./check` enforces on every change.

## What changes

- Workspace lints: rustc's `unsafe_code` forbidden, plus `unreachable_pub`,
  `unused_qualifications`, the `rust_2018_idioms` group,
  `missing_debug_implementations`, `trivial_numeric_casts` and `unused_lifetimes`.
- Clippy: the `pedantic` and `cargo` groups, and selected `nursery` and
  `restriction` lints, each listed with the reason it is on. `clippy.toml` allows
  `unwrap` and `expect` in tests only.
- A `rustfmt.toml` with the stable options the project relies on.
- Every finding is fixed in code. Where a lint is wrong for a specific line, a
  local `#[expect(clippy::..., reason = "...")]` says why.

## Observable outcome

`./check` passes under the new settings, and the benchmark and all tests are
unchanged.

## Out of scope

Behaviour changes, refactoring beyond what the lints require, and unstable
rustfmt options.
