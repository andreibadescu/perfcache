# perfcache

## Discovery

Reuse known answers. Ask one consequential question at a time with a suggested
default. Stop when the first outcome is testable. For discovery alone, reply in chat.

- Who will use this and what should they accomplish in the first version?
- Give one example of success, one failure to handle and one thing to leave out.
- Where must this run, and what constraints would change the design?

## Develop

When building, replace Discovery with the goal, exclusions and assumptions.
Replace these setup notes with tested instructions, a demo, formatting and a
focused test command. Keep the stack small. Pin tools and lock dependencies.

1. Provision a reusable non-root dev container or VM with Git and the agent's
   tools. Limit mounts, resources and network. Keep home, credentials and Docker
   socket out. Use a disposable VM for untrusted or privileged work.
2. The default `runner=workspace` in check requires `STARTER_WORKSPACE=1` from
   guest provisioning only. For disposable offline checks, set runner to a
   preloaded `name@sha256:digest` with sh, tar and dependencies. Document any
   necessary `runner=native` exception.
3. Configure quality for strict compilation, types or schemas, warning-free lint,
   check-only formatting and behavior tests. Respect EditorConfig. Explain exceptions.

## Verify

Finish with one full check per revision. Security includes normal checks and
image includes security. For planned work use `./flow NAME ready REVIEWED_SHA`
with the same optional security or image arguments.

| When | Command |
| --- | --- |
| Formatting and lint during development | `./check style` |
| Ordinary change | `./check` |
| Dependencies, infrastructure or non-container releases | `./check security` |
| Each final container archive | `./check image /path/to/image.tar` |
| Independent inventory reassessment | `./check sbom /path/to/inventory.cdx.json` |

Scans require Trivy. Image checks also use jq. Keep the inventory with the release.

Demonstrate a useful result from a clean checkout and check one realistic failure.

## Release

Test setup and build from a clean checkout of the reviewed commit. Exclude Git
and private inputs from Docker builds. Record commit, target, archive hash, SBOM
and registry digest per image. Review permissions, migrations and rollback.
Preview first. After authorized deployment, test health and the main journey.
