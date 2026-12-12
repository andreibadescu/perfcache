---
name: adversarial-review
description: Challenge a proposal, plan or implementation against its acceptance scenarios. Use for explicit reviews, consequential changes and targeted rechecks after fixes.
---

# Challenge a claim

Work read-only. Prefer fresh context. State whether this is an independent review
or self-review. Read the goal and scenarios first. Predict a counterexample before
reading the author's conclusion.

- **Plan** — Trace a difficult scenario through the tasks. Look for an omitted dependency,
  unresolved requirement or design choice that could invalidate the plan.
- **Code** — Check the full diff from the base, including staged, unstaged and new files.
  Exercise the real interface or a safe fixture. Verify that tests catch the failure.
- **Risk** — Try a repeat invocation, game restart, failed UI request or interrupted
  rollout as appropriate. Check permissions, isolation and recovery. Avoid live changes.

Report scope, checks run and gaps. Give each finding an ID, location, trigger, expected
and observed behavior, impact and how to verify it. Separate risks from proven defects.

- **Block** for broken requirements, regressions, material safety risks or missing
  critical evidence. Keep optional improvements separate. No finding quota.
- **Pass** when the evidence supports every scenario and no blockers remain. Include
  the full reviewed commit ID only for a clean committed candidate.

For review-only requests, stop here. During implementation, return blockers to the
writer for reproduction and the fix loop in AGENTS.md. Recheck each original ID,
adjacent behavior and the new commit before passing. Escalate unresolved blockers
with the evidence and smallest decision needed. Never weaken a requirement to pass.
