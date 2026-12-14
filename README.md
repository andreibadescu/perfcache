# perfcache

perfcache is a two-tier cache written in Rust: a small in-process cache (L1) in
each application instance, kept coherent by a shared cache server (L2) that
pushes invalidations. v1 measures its read latency, its protection against
stampedes on expiring keys, and its hit rate per megabyte against Redis, Valkey
and Dragonfly on the same machine.

## Documentation

The documentation is a local site built with mdBook from `docs/src/`, with the
Rust API reference. Build it, then open `target/site/index.html` in a browser:

```sh
scripts/dev-vm run scripts/docs
```

The pages read as Markdown too:

- [Introduction](docs/src/introduction.md): goal, scope and assumptions
- [Development](docs/src/development.md): the development and lab VMs, isolation and commands
- [L1 cache](docs/src/l1-cache.md), [L2 server](docs/src/server.md),
  [Command line](docs/src/cli.md) and [Two-tier client](docs/src/client.md)
- [Deploy](docs/src/deploy.md): container image, Helm chart and `kubectl` manifest
- [Benchmarks](docs/src/benchmarks.md): method, results and limits

## Quick start

On the macOS host, install Colima, then:

| Command | Effect |
| --- | --- |
| `scripts/dev-vm up` | Create the development VM and image. Safe to rerun |
| `scripts/dev-vm run ./check` | Formatting, lint, build, tests and documentation |
| `scripts/dev-vm run scripts/docs` | Build the documentation site into `target/site/` |

Everything builds and runs in the development container. See
[Development](docs/src/development.md) before changing anything.

## Security

perfcache has no authentication and no TLS, so run it only where trusted clients
alone can reach it. Report vulnerabilities as described in [SECURITY.md](SECURITY.md).

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option. Unless you explicitly state otherwise,
any contribution you submit for inclusion in perfcache, as defined in the Apache-2.0
license, is dual licensed as above, without any additional terms or conditions.

<!-- ANCHOR: verify -->
## Verify

Finish with one full check per revision. Security includes normal checks and
image includes security. For planned work use `./flow NAME ready REVIEWED_SHA`
with the same optional security or image arguments, on a clean clone of the
reviewed commit: `scripts/lab run REVIEWED_SHA ./flow NAME ready REVIEWED_SHA`.

| When | Command |
| --- | --- |
| Formatting and lint during development | `./check style` |
| Ordinary change | `./check` |
| Dependencies, infrastructure or non-container releases | `./check security` |
| Each final container archive | `./check image /path/to/image.tar` |
| Independent inventory reassessment | `./check sbom /path/to/inventory.cdx.json` |

Provision Trivy in the guest. Allow database downloads or preload and refresh
the databases and disable updates for offline use. Source and image scans need GNU tar.
Image checks also need jq and sha256sum or shasum. Keep inventories with releases.

Demonstrate a useful result from a clean checkout and check one realistic failure.
<!-- ANCHOR_END: verify -->

<!-- ANCHOR: release -->
## Release

Test setup and build from a clean checkout of the verified commit before archival.
Exclude Git and private inputs from Docker builds. Record commit, target, archive hash, SBOM
and registry digest per image. Review permissions, migrations and rollback.
Preview first. After authorized deployment, test health and the main journey.
<!-- ANCHOR_END: release -->
