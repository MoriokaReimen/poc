---
type: Requirement
title: Signal exit
description: Restore the terminal when POC is stopped by a signal such as kill.
status: stable
generated: { by: claude-code/claude-opus-5-5, at: "2026-12-20T11:19:24Z" }
---

# Signal exit

## Summary
Stopping POC with `kill`, or closing its terminal, ends it as cleanly as pressing `q`, so the shell stays usable. It implements the signal part of C-21 and C-23 in the [app-wide contract](../contract.md).

## Functional Requirements
- FR-1: SIGTERM, SIGINT and SIGHUP end the app in every state, also while a dialog is open or the terminal is too small.
- FR-2: The terminal is restored before the app ends.
- FR-3: The exit code is 143 after SIGTERM, 130 after SIGINT and 129 after SIGHUP.
- FR-4: Nothing is written to the error output.
- FR-5: A failure to restore the terminal after a signal does not change the exit code and is not reported, because the terminal may be gone.

## Acceptance Criteria
"Started" means: an 80x24 fake terminal that records calls, just after startup, no key pressed. The test delivers the signal as an event.

- AC-1 (FR-1, FR-2, FR-3, FR-4): Given the app is started, when SIGTERM arrives, then the terminal is restored exactly once, the error output is empty and the exit code is 143.
- AC-2 (FR-3): Given the app is started, when SIGINT arrives, then the exit code is 130. When SIGHUP arrives instead, then the exit code is 129.
- AC-3 (FR-1): Given the app is started and the user has pressed `?`, when SIGTERM arrives, then the exit code is 143. The same holds on a 79x24 terminal without pressing `?`.
- AC-4 (FR-5): Given the app is started and restoring the terminal fails with the error `gone`, when SIGHUP arrives, then the error output is empty and the exit code is 129.

Automated tests do not use a real terminal. The verifier also sends SIGTERM to the built program in a pseudo-terminal, and checks the exit code and that the terminal is restored.

## Out of Scope
- SIGKILL, which no program can handle.
- Suspending with SIGTSTP and resuming with SIGCONT.
- Platforms other than Linux.
