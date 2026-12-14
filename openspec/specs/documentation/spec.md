# documentation Specification

## Purpose

The documentation site: mdBook pages built with the Rust API reference into `target/site/`, read from local files, checked by `./check`, with one home per fact between the site and the README.

## Requirements

### Requirement: Local documentation site

`scripts/docs` SHALL build a documentation site with one page per topic and the
Rust API reference of the library crates into `target/site/`, readable from
local files without a server.

#### Scenario: Site builds in the development container

- **WHEN** `scripts/dev-vm run scripts/docs` runs on a clean checkout
- **THEN** it exits 0, `target/site/index.html` exists, the sidebar lists every page in `docs/src/SUMMARY.md`, and `target/site/api/` holds the reference for `perfcache`, `perfcache_core` and `perfcache_server`

#### Scenario: Site reads from local files

- **WHEN** the built site is checked for every relative link, asset and fragment in its pages, and opened from `file://`
- **THEN** each resolves to a file and an `id` in `target/site/`, including the links into the API reference, and search runs without a server

#### Scenario: mdBook is pinned in both environments

- **WHEN** the development image is built and the lab VM is provisioned
- **THEN** both install mdBook 0.5.4 after checking its SHA-256, and `mdbook --version` prints `mdbook v0.5.4`

### Requirement: Documentation stays correct

`./check` SHALL fail when the site cannot be built, a page link or fragment is
broken, or the Rust docs have warnings. Code examples in the site SHALL be the
example programs that `./check` compiles.

#### Scenario: Broken documentation fails the check

- **WHEN** a disposable clone links a page to a missing file, links to a missing heading, includes a missing file, or adds a broken intra-doc link to a library crate
- **THEN** `./check` exits non-zero in each case and names the problem

#### Scenario: Examples in the site are the compiled programs

- **WHEN** the site is built
- **THEN** the L1 cache and two-tier client pages show `examples/l1.rs` and `examples/two_tier.rs` exactly, and the README holds no copy of them

### Requirement: One home per fact

Every section of the former README SHALL live in exactly one place. The README
SHALL keep what perfcache is, a quick start, where the documentation is, and the
Verify and Release sections, which the site includes.

#### Scenario: Every former section has one home

- **WHEN** each heading of the README at the base commit is looked up in the new README and in `docs/src/`
- **THEN** each section's text is in exactly one of them, apart from link changes and the two-tier instructions, and the site shows Verify and Release from the README

#### Scenario: Two-tier example runs as documented

- **WHEN** the two-tier client page's commands run in one development container
- **THEN** the example reaches the server and prints the output the page shows

### Requirement: Deployment facts are documented

The documentation SHALL state that perfcache has no authentication or TLS and
belongs on a private network, how to size the server's memory for its
connections, and claims that match the code.

#### Scenario: Server docs state the trust model and the memory bound

- **WHEN** a reader opens the L2 server page
- **THEN** it says the server has no authentication or TLS and must only be reachable by trusted clients, and gives the worst-case memory as a formula of the memory limit, the connection limit, the frame limit and the value limit

#### Scenario: Example output and memory claims are current

- **WHEN** the L1 example runs on 6 CPUs and the benchmark page is compared with the server page
- **THEN** the page shows the example's real output, and the benchmark page does not claim the limit covers allocator overhead

### Requirement: Observability is documented

The documentation SHALL list every metric the server exposes and explain how to
collect its logs and metrics without changes to perfcache.

#### Scenario: Every metric is documented

- **WHEN** a test reads `/metrics` from a running server
- **THEN** every metric in it has a row on the Observability page with the type the server declares

#### Scenario: An undocumented metric fails the check

- **WHEN** a metric's row is missing from the Observability page, or gives another type than the server declares
- **THEN** the test fails and names the missing row

#### Scenario: Log collection is explained

- **WHEN** a reader opens the Observability page
- **THEN** it shows how to send the logs to Loki and to Elasticsearch, and how an OpenTelemetry Collector takes the metrics and logs, without any change to perfcache

### Requirement: Tuning guide

The documentation SHALL explain every server setting with its default, when to
change it and why, SHALL show how to size a deployment, and SHALL record why
there are no profiles.

#### Scenario: Profiles are decided by measurement

- **WHEN** the server runs at 16, 64 and 256 shards in the lab
- **THEN** its fixed memory, hit rate per MB and throughput are recorded, and the Tuning page states them and why no profile ships

#### Scenario: Every server setting is on the Tuning page

- **WHEN** a test reads `perfcache server --help`
- **THEN** every flag it lists appears on the Tuning page

#### Scenario: A missing setting fails the check

- **WHEN** a setting's flag is missing from the Tuning page
- **THEN** the test fails and names it

#### Scenario: The sizing example follows the documented bound

- **WHEN** the worked example is recomputed from the formula on the L2 server page
- **THEN** its worst-case and typical figures match
