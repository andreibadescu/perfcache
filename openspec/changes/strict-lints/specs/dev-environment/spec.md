# Development environment

## ADDED Requirements

### Requirement: Strict lints in checks

`./check` SHALL enforce the workspace's strict rustc and Clippy lint set and the
project's rustfmt settings on every crate, with exceptions only as local
`#[expect]` attributes that state a reason.

#### Scenario: Strict lints pass

- **WHEN** `./check` runs in the development container
- **THEN** formatting, the strict lint set, the build and all tests pass with no warnings

#### Scenario: A strict lint violation fails the check

- **WHEN** a disposable clone adds `unwrap()` to library code
- **THEN** `./check` fails and names `clippy::unwrap_used`
