---
name: check
description: Run the Podcast on Console Completion Checklist from CLAUDE.md (fmt, unit and integration tests, clippy, machete, complexity) and report each result. Use before committing, or when the user asks whether the code is clean.
argument-hint: "[path, defaults to the current directory]"
---

Run every item of the Completion Checklist in the root `CLAUDE.md` in `$ARGUMENTS` (or the current directory if no path was given). Run them in order, and keep going after a failure so the report is complete:

1. `cargo fmt --all --check`
2. `cargo test --lib --bins`
3. `cargo test --test '*'`
4. `cargo clippy --all-targets -- -D warnings`
5. `cargo machete`
6. `rust-code-analysis-cli -m -O json -p src`: list every function whose cyclomatic complexity is above 10 or whose cognitive complexity is above 15, with its file and line. Use `jq` to filter the JSON; do not dump it.

If a tool is missing, install it as `CLAUDE.md` says and retry.

Report a table with one row per item (pass/fail plus the key error lines), then one line: `ALL PASS`, or the items that failed. Fix nothing unless the user asks.
