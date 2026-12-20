# Podcast on Console

Podcast player with a TUI (text user interface), written in Rust.

## Project Layout
- `specs/<feature-name>/requirement.md` — source of truth for each feature (format in `specs/CLAUDE.md`).
- `specs/contract.md` — app-wide requirements every feature must also meet, unless a feature spec explicitly overrides a rule.
- `src/` — implementation; unit tests live in the same file in a `#[cfg(test)] mod tests` block.
- `tests/` — integration tests, one file per feature (`tests/<feature-name>.rs`), driving the app through its library API with key events and an in-memory screen (see `.claude/rules/testing.md`).
- `.claude/rules/` — spec, coding and testing rules (`specs.md`, `coding.md`, `testing.md`) and working tips. Read the matching file before writing specs, code or tests.
- `.claude/worktrees/<feature-name>/` — temporary per-feature git worktrees (git-ignored; see Workflow).

## Commands
| Purpose | Command |
|---|---|
| Unit tests | `cargo test --lib --bins` |
| Integration tests | `cargo test --test '*'` |
| Format | `cargo fmt --all` |
| Lint | `cargo clippy --all-targets -- -D warnings` |
| Lint autofix | `cargo clippy --fix --allow-dirty --allow-staged --all-targets` |
| Unused deps | `cargo machete` |
| Complexity metrics | `rust-code-analysis-cli -m -O json -p src` |

If `cargo machete` or `rust-code-analysis-cli` is missing, install it with `cargo install cargo-machete` / `cargo install rust-code-analysis-cli`.

## Workflow for a Feature
Given a `<feature-name>` (kebab-case, matching its `specs/` directory), do these steps in order:

Delegate steps 3–5 to the subagents in `.claude/agents/`, passing each the feature name and the absolute worktree path. The main session does steps 1, 2 and 6 itself, because only it can ask the user questions and merge.
- Step 3 → `test-writer`
- Steps 4–5 → `implementer`
- Before step 6 → `verifier` (read-only). Merge only after it reports `PASS`; on `FAIL`, send its findings back to `implementer` and verify again.

1. **Isolate.** From the base branch (`master`), create a branch and a worktree, then do all later work inside the worktree:
   ```sh
   git worktree add .claude/worktrees/<feature-name> -b feature/<feature-name> master
   cd .claude/worktrees/<feature-name>
   ```
   Run this from the repo root. `.claude/worktrees/` is git-ignored, so worktrees never show up as untracked files.
   If the branch or worktree already exists, stop and ask instead of reusing or overwriting it.
2. **Read the spec.** Read `specs/<feature-name>/requirement.md` and `specs/contract.md` (if it exists), and list the feature's functional requirements and acceptance criteria. If `requirement.md` is missing, a requirement is ambiguous or contradictory, or it conflicts with the contract without an explicit override, stop and ask instead of guessing.
3. **Write tests first.** Write unit tests for the functions and edge cases you plan to add, and integration tests covering every acceptance criterion (key presses, screen content, files written, exit codes).
4. **Implement.** Write the code that satisfies `requirement.md` and `contract.md` and makes the tests pass.
5. **Verify.** Run every check in the Completion Checklist inside the worktree. Fix failures and re-run until all pass. Re-run the tests after any clippy autofix or refactor.
6. **Merge and clean up.** Only after step 5 passes: commit on `feature/<feature-name>`, then merge into `master` and remove the worktree and branch:
   ```sh
   git -C <repo-root> merge --no-ff feature/<feature-name>
   git -C <repo-root> worktree remove .claude/worktrees/<feature-name>
   git -C <repo-root> branch -d feature/<feature-name>
   ```
   If the merge conflicts, stop and ask. Never use `git branch -D`, `git worktree remove --force`, or force-push to get past an error.

## Scope
These limits apply to every feature, whichever agent does the work.
- Change only files needed for `<feature-name>` and its tests. If a shared module must change, say so in your report.
- Do not implement behavior that `requirement.md` or `contract.md` does not ask for.

## Completion Checklist
Report a task as done only when all of these pass with zero errors or warnings:
- [ ] `cargo fmt --all --check`
- [ ] `cargo test --lib --bins`
- [ ] `cargo test --test '*'`
- [ ] `cargo clippy --all-targets -- -D warnings`
- [ ] `cargo machete`
- [ ] No function has cyclomatic complexity > 10 or cognitive complexity > 15 (`rust-code-analysis-cli -m -O json -p src`)

If any check cannot be made to pass, report which one and why. Do not report the task as complete.
