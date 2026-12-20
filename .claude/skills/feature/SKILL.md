---
name: feature
description: Run the full Podcast on Console feature workflow from CLAUDE.md for one spec (worktree, tests first, implement, verify, merge) using the test-writer, implementer and verifier agents. Use when the user asks to implement or build a feature from specs/.
argument-hint: <feature-name>
disable-model-invocation: true
---

Implement feature `$ARGUMENTS` by following "Workflow for a Feature" in the root `CLAUDE.md`. If no feature name was given, list the directories in `specs/` and ask which one.

1. **Isolate.** From the repo root, check that neither `feature/$ARGUMENTS` nor `.claude/worktrees/$ARGUMENTS` exists (`git branch --list`, `git worktree list`). If either one exists, stop and ask. Otherwise run step 1 of `CLAUDE.md`. Keep the absolute worktree path as `WT`.
2. **Read the spec.** Read `specs/$ARGUMENTS/requirement.md` and `specs/contract.md` (if it exists), and show the user the feature's FR (functional requirement) and AC (acceptance criterion) IDs in a short list. If `requirement.md` is missing, ambiguous or contradictory, or conflicts with the contract without an explicit override, stop and ask. Subagents cannot ask, so settle every question here.
3. **Tests.** Run the `test-writer` agent with the feature name and `WT`. If it reports a spec question, ask the user, then run it again.
4. **Implement.** Run the `implementer` agent with the feature name and `WT`.
5. **Verify.** Run the `verifier` agent with the feature name and `WT`. On `FAIL`, send its findings to `implementer` and verify again. If the same problem fails three times, stop and report it to the user.
6. **Merge.** Only after the verifier reports `PASS`: in `WT`, review `git status` and commit with a message naming the feature. Then run the merge and cleanup commands from step 6 of `CLAUDE.md`. If the merge conflicts, stop and ask. Never use `branch -D`, `worktree remove --force` or force-push.

Report: the FR/AC coverage, the files changed (flag any shared module), the verifier result, and the merge commit.
