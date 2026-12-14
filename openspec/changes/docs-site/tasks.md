# Tasks: a documentation site

## 1. Tooling

- [ ] 1.1 Pin mdBook 0.5.4 in `scripts/tools.lock`, list it in `scripts/vm-provision`, and rebuild the development image
- [ ] 1.2 Add `scripts/docs` with the link check, show that it fails on broken links, fragments, includes and intra-doc links, and run it from `quality`

## 2. Content

- [ ] 2.1 Move the README's sections into `docs/src/` pages, include Verify and Release from the README, include the example programs, and remove `tests/readme.rs`
- [ ] 2.2 Run the two-tier example in the same container as the server in its instructions

## 3. Verification

- [ ] 3.1 Run `./check`, build the site, verify each scenario and record the evidence

## Evidence
