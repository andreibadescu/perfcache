# Design: OpenSpec CLI in the development environment

- **Node.js** 26.15.0 LTS, the 2026-12-07 security release, from the official
  linux-arm64 tarball, checked against the SHA-256 in nodejs.org's
  `SHASUMS256.txt`. `scripts/install-tools` gains directory entries: a member
  ending in `/` is unpacked into `/opt/NAME` and its `bin/` is linked into
  `/usr/local/bin`. The release signature is not checked; the checksum is.
- **OpenSpec** 2.4.1 from npm. `devenv/openspec/package.json` pins it exactly and
  `package-lock.json` pins every dependency with an integrity hash. The lockfile
  is generated in the development container. `scripts/install-openspec` runs
  `npm ci --ignore-scripts` into `/opt/openspec`, owned by root and read-only to
  the user, and links `openspec` into `/usr/local/bin`. No package declares an
  install script, and `--ignore-scripts` makes sure none runs.
- **`tar` override.** OpenSpec depends on `skills`, which asks for `tar` `^7.5.22`.
  `tar` 7.5.24 has 21 HIGH advisories, all fixed in 8.x, and `./check security`
  fails on them. `package.json` overrides `tar` to 8.1.3 (published 2026-12-05,
  older than 7 days). `openspec validate` does not unpack archives; the override
  could break only the `skills` installer, which this project does not use.
- **Where:** the development image (so `./check` validates during development)
  and the lab VM (so final `./flow` runs validate). The image tag hashes the new
  inputs, and `scripts/lab` ships them with the commit under test.
- **Exception to the 7-day rule**, approved by the owner on 2026-12-13: OpenSpec
  2.4.1 (published 2026-12-12), Node.js 26.15.0 (2026-12-07, security release),
  and every package in OpenSpec's lockfile younger than 7 days, listed in
  `devenv/openspec/EXCEPTIONS` with its publish date.
- **Telemetry:** `./check` already sets `OPENSPEC_TELEMETRY=0`.
- **Recovery:** nothing is stateful. Rebuilding the image or recreating the lab
  VM reinstalls from the pins.
