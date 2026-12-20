# specs/

Feature requirements for Podcast on Console. Each feature's `requirement.md` is the source of truth for its implementation and tests (see the workflow in the root `CLAUDE.md`).

## Layout
```text
specs/                    # OKF v0.3 bundle root (rules: `.claude/rules/okf.md`)
├── CLAUDE.md             # this file; not part of the bundle content, no frontmatter
├── index.md              # bundle metadata (`okf_version: "0.3"`) and a list of every spec
├── log.md                # optional: change history, newest date first
├── contract.md           # app-wide requirements (key bindings, screen layout, messages, exit codes)
└── <feature-name>/
    ├── requirement.md    # requirements for one feature
    └── ...               # optional fixtures: sample inputs, expected outputs
```

- `<feature-name>` is kebab-case (e.g. `feed-subscription`). The same name is used for the branch (`feature/<feature-name>`) and the integration test file (`tests/<feature-name>.rs`).
- `index.md` and `log.md` are reserved names: never use them for a spec.
- One feature per directory. Put fixtures next to `requirement.md`; tests load them by path (`specs/<feature-name>/<file>`) instead of copying them.

## contract.md
Holds requirements that apply to every feature, so feature specs need not repeat them. Every feature must satisfy it in addition to its own `requirement.md`.
- Read it together with `requirement.md` whenever you read a spec.
- A feature spec may override a contract rule only by stating so explicitly (e.g. "Overrides contract C-2: ..."). Any other conflict is a contradiction: stop and ask.
- Give contract rules IDs `C-n`.
- Its frontmatter uses `type: Contract`; otherwise it matches the `requirement.md` frontmatter below.

## requirement.md Format
Start with OKF (Open Knowledge Format) frontmatter, then use these sections so requirements map directly to tests:

```markdown
---
type: Requirement
title: <Feature title>
description: <one sentence; reused in specs/index.md>
status: draft                # draft | stable | deprecated
generated: { by: <producer>/<version>, at: "<YYYY-MM-DDTHH:MM:SSZ>" }
---

# <Feature title>

## Summary
One or two sentences on what the feature does and why.

## Functional Requirements
- FR-1: <one testable behavior>
- FR-2: ...

## Acceptance Criteria
- AC-1 (FR-1): Given <terminal size and state>, when <keys pressed or event>, then <screen lines / state / exit code>.
- AC-2 ...

## Out of Scope
- <behavior this feature must not add>
```

Example criterion (shows the format only; it does not define behavior):
```markdown
- AC-1 (FR-1): Given an 80x24 terminal with the feed URL input open,
  when the user types `abc` and presses `Enter`, then the bottom line is
  `invalid feed URL: abc` and the input stays open.
```

- Every FR (functional requirement) is covered by at least one AC (acceptance criterion); every AC names the FR(s) it covers.
- Acceptance criteria state the terminal size, the starting state, the exact keys or event (e.g. playback ends, download fails), and the exact text and position of the screen lines that matter. For behavior outside the screen (command-line arguments, startup errors, quitting), state exact stdout/stderr and exit code. Avoid "an error is shown"; write the message.
- IDs are per feature and stable: never renumber or reuse an ID. Mark removed ones `FR-3: (removed)`.
- Tests reference IDs in their names: `fn ac_1_invalid_feed_is_reported()` for integration tests, `fn fr_2_...` for unit tests where it fits.

## Rules for Claude
- Treat specs as read-only. Do not create, edit, or delete files under `specs/` unless the user asks.
- If a spec is missing, incomplete, or contradictory (including with `contract.md`), stop and ask instead of filling the gap yourself.
- Behavior listed under Out of Scope must not be implemented, even if it seems useful.
