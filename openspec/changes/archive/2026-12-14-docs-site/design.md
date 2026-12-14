# Design: a documentation site

- **Tool.** mdBook 0.5.4 (released 6 July 2026), the official
  `aarch64-unknown-linux-musl` build, pinned in `scripts/tools.lock` with the
  SHA-256 GitHub publishes (`753e5c5c…6d44`, checked against a download).
  `install-tools` already installs it in the development image and the lab VM.
- **Layout.** `docs/book.toml` and `docs/src/` with `SUMMARY.md`. `create-missing`
  is off, so a missing page fails the build instead of being created empty. The
  Rust playground buttons are off: the examples need a server and Tokio, and
  reading must not need the network.
- **One source per fact.** The README's sections move into pages unchanged
  except for links and the fix below. Verify and Release stay in the README,
  because the working agreement points agents there, and the site pulls them in
  with mdBook's `{{#include ../../README.md:verify}}` between
  `<!-- ANCHOR: ... -->` comments, which GitHub does not show. The L1 and
  two-tier examples are `{{#include}}`d from `crates/perfcache/examples/`, which
  `./check` compiles, so `tests/readme.rs` is no longer needed.
- **API reference.** `cargo doc --no-deps` for `perfcache`, `perfcache-core` and
  `perfcache-server`, from a clean `target/doc`, copied to `target/site/api/`.
  An API page links each crate. The CLI and the benchmark harness are binaries
  with no public API.
- **Build.** `scripts/docs` runs only in the container or lab
  (`STARTER_WORKSPACE=1`), with the same `RUSTFLAGS` and `RUSTDOCFLAGS` as
  `quality`, so `./check` reuses the build cache. mdBook clears its output folder,
  so the API reference is copied in afterwards.
- **Link check.** A short Python check, inline in `scripts/docs` because
  `python3` is in both environments, parses every book page in `target/site/`
  (not the rustdoc pages, which rustdoc checks itself) and fails on a relative
  link or asset that names a missing file, or a `#fragment` that names no `id`
  in its target. External links are not fetched.
- **Reading.** The site works from `file://`: mdBook loads its search index as a
  script, and every link is relative. No port is forwarded.
- **Recovery.** Generated output only, in `target/site/`. Delete it and rebuild.
