# A documentation site

## Why

All user and developer documentation sits in one 580-line README. It is hard to
read from start to end and hard to find a topic in, and the Rust API docs are
never built.

## Who benefits

- Readers and the owner: a local site with a sidebar, search, one page per topic
  and the API reference, opened from files without a server.
- Maintainers: each fact lives in one place, and broken pages or links fail
  `./check`.

## What changes

- An mdBook book in `docs/` with one page per topic: introduction, development,
  L1 cache, L2 server, command line, two-tier client, benchmarks, verify and
  release, and the API reference.
- `scripts/docs` builds the book and the rustdoc of the library crates into
  `target/site/` and checks that every link in the book resolves. `./check` runs it.
- mdBook 0.5.4 is pinned by SHA-256 in `scripts/tools.lock`, in the development
  image and the lab VM.
- The README shrinks to what perfcache is, a quick start, where the docs are,
  and the Verify and Release sections, which the site includes rather than copies.
- The docs pages include the example programs that `./check` compiles, so the
  README example test goes away.
- The two-tier example instructions now run the example in the same container
  as the server, which a separate container cannot reach.

## Observable outcome

`scripts/dev-vm run scripts/docs`, then open `target/site/index.html` in a browser.

## Out of scope

- Publishing the site (GitHub Pages or other hosting) and a live-reload server,
  which would need a forwarded port.
- New content beyond moving and linking what exists, apart from the corrected
  two-tier instructions.
