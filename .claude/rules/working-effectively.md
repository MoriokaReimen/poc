# Working effectively in Podcast on Console

These rules add to the root `CLAUDE.md`; they do not replace it. Where they touch a section of it, that section is named.

## Before the first feature
Check these once, before the first feature starts.
- There is no `Cargo.toml` yet. If it is missing, stop and ask before creating it (crate name, dependencies). Every command in `CLAUDE.md` → Commands needs it.
- `.claude/settings.json` has a PostToolUse hook that runs `rustfmt --edition 2024` on every edited `.rs` file. `Cargo.toml` must set `edition = "2024"`, or `cargo fmt --all --check` (Completion Checklist) will disagree with the hook.

## While working in a worktree (`CLAUDE.md` → Workflow for a Feature)
- Iterate narrowly: run only the tests you touch (`cargo test --test <feature-name>`, `cargo test --lib <module>::tests`). Run the full Completion Checklist once, in step 5, or with the `/check` skill.
- Share the build cache: prefix cargo commands in a worktree with `CARGO_TARGET_DIR=<repo-root>/target`, so each feature does not rebuild every dependency. Cargo locks the cache, so parallel builds wait for each other.
- Settle spec questions in the main session (step 2). Subagents cannot ask the user; give them the feature name and the absolute worktree path, nothing else needs to be re-explained because they read `CLAUDE.md` themselves.

## Reading code
- Use the rust-analyzer LSP (Language Server Protocol) tool (definitions, references, hover) for Rust symbols instead of grep.
- Never read or search `target/`.
- Use Context7 before using a crate API not already used in this repo (see `context7.md`).

## Committing (`CLAUDE.md` → step 6)
Commit only after the Completion Checklist passes.
- Message format: `[<feature-name>] <imperative summary>` (e.g. `[feed-subscription] Subscribe to a podcast feed by URL`).
- Commit feature work only on `feature/<feature-name>`, never directly on `master`.
