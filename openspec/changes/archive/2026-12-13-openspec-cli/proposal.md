# OpenSpec CLI in the development environment

Follows `dev-container`.

## Why

`./check` validates the OpenSpec changes only when the `openspec` command exists.
It never did, so every check so far reported "OpenSpec CLI unavailable" and the
plans were reviewed by hand.

## Who benefits

- The owner and reviewers: malformed plans, specs or evidence fail `./check` and
  `./flow` instead of passing unnoticed.

## What changes

- The development image and the lab VM install Node.js 26.15.0 and OpenSpec 2.4.1,
  pinned: Node by SHA-256 in `scripts/tools.lock`, OpenSpec and its dependencies
  by a committed npm lockfile with integrity hashes, installed without scripts.
- Both are younger than the 7-day rule. The owner approved the exception, which
  is recorded with each package's age.
- Existing changes are corrected wherever strict validation finds a real problem.

## Observable outcome

`./check` in the development container and in the lab VM, and so `./flow`, run
`openspec validate --all --strict` instead of reporting the CLI as missing, and a
malformed change makes them fail.

## Out of scope

Archiving changes, OpenSpec's editor integrations and slash commands, and Node.js
for anything other than the OpenSpec CLI.
