# Tasks: a documentation site

## 1. Tooling

- [x] 1.1 Pin mdBook 0.5.4 in `scripts/tools.lock`, list it in `scripts/vm-provision`, and rebuild the development image
- [x] 1.2 Add `scripts/docs` with the link check, show that it fails on broken links, fragments, includes and intra-doc links, and run it from `quality`

## 2. Content

- [x] 2.1 Move the README's sections into `docs/src/` pages, include Verify and Release from the README, include the example programs, and remove `tests/readme.rs`
- [x] 2.2 Run the two-tier example in the same container as the server in its instructions

## 3. Verification

- [x] 3.1 Run `./check`, build the site, verify each scenario and record the evidence

## Evidence

- PASS | Site builds in the development container | scripts/dev-vm run scripts/docs at 435a4c6, and ./check, which now runs it | exit 0 and "Built target/site/index.html"; toc.html links all 9 pages in SUMMARY.md (introduction, development, l1-cache, server, cli, client, benchmarks, verify, api); target/site/api/ holds perfcache, perfcache_core and perfcache_server; ./check exit 0 with 136 tests in 19 suites, one fewer than before because tests/readme.rs is gone
- PASS | Site reads from local files | the link check in scripts/docs over every book page except 404.html, plus static inspection of the search code | every relative href and src resolves to a file inside target/site/ and every #fragment to an id, including api.html's links to api/perfcache/index.html, api/perfcache_core/index.html and api/perfcache_server/index.html; search loads searchindex-9db9a2af.js through a script tag, with no fetch, so it works from file://; 404.html is skipped because its links are absolute for web servers; not opened in a browser by the author
- PASS | mdBook is pinned in both environments | scripts/dev-vm up after adding the tools.lock line, then scripts/dev-vm run mdbook --version; scripts/lab run 435a4c6 sh -c 'mdbook --version && sh scripts/docs' | install-tools checked SHA-256 753e5c5c…6d44, which matches the digest GitHub publishes for mdbook-v0.5.4-aarch64-unknown-linux-musl.tar.gz and a separate download; both print mdbook v0.5.4, vm-provision lists "mdbook: mdbook v0.5.4", and the lab built the site
- PASS | Broken documentation fails the check | a disposable clone of d82a4b3 in the container: a link to nowhere.md, a link to server.md#no-such-heading, an include of examples/gone.rs, and `//! See [NoSuchItem].` in perfcache's lib.rs, each run through scripts/docs; then ./check with the missing heading | exits 1, 1, 1 (after the fix at 435a4c6, see below) and 101, naming "cli.html: nowhere.html names a missing file", "server.html#no-such-heading names a missing fragment", "mdBook reported errors or warnings." after its ERROR line, and "unresolved link to `NoSuchItem`"; ./check exited 1 with the fragment message. The missing include first exited 0, because mdBook logs the error but still exits 0, so scripts/docs now fails on any ERROR or WARN line
- PASS | Examples in the site are the compiled programs | compare the rust code block text of l1-cache.html and client.html with examples/l1.rs and examples/two_tier.rs, and grep the README | both identical apart from the final newline mdBook trims; the pages use {{#include}}, the README has no rust block, and ./check compiles both examples
- PASS | Every former section has one home | every non-blank line of README.md at 28309a2 counted across the new README.md, docs/src/*.md and the two example files | 419 of 445 distinct lines have exactly as many copies as before; the other 26 are the renamed or demoted headings, the "described below", "as above" and #benchmarks link lines, the L1 example table row, the two-tier instructions (which reuse the command-line page's three setup commands), the generic table header rows and the page title; verify.html shows the README's Verify and Release sections through the anchors, with no ANCHOR text
- PASS | Two-tier example runs as documented | the client page's commands in one scripts/dev-vm run container | the example printed the four documented lines and the ClientMetrics line, which the page now also shows; the old instructions ran the example in a separate container that cannot reach the server
