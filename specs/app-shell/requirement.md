---
type: Requirement
title: App shell
description: Start the app, switch between four empty tabs, show help and quit cleanly.
status: stable
generated: { by: claude-code/claude-opus-5-5, at: "2026-12-20T11:02:25Z" }
---

# App shell

## Summary
The frame that every later feature fills in: the four screen areas, tab switching, help, the size check, and a clean start and exit. It follows the [app-wide contract](../contract.md).

## Functional Requirements
- FR-1: At startup the screen shows the tab bar, content panel, player panel and status line, with the Podcasts tab selected.
- FR-2: `1`, `2`, `3` and `4` select the tabs Podcasts, My Lists, YouTube Music and Downloads.
- FR-3: `Tab` selects the next tab, and goes from Downloads to Podcasts.
- FR-4: Each tab shows its own text for an empty tab.
- FR-5: `?` opens the help dialog, centered on the screen.
- FR-6: `?` and `Esc` close the help dialog.
- FR-7: While help is open, keys other than `?`, `Esc` and `Ctrl+C` do nothing.
- FR-8: `q` quits when no dialog is open.
- FR-9: `Ctrl+C` quits in every state.
- FR-10: A terminal smaller than 80x24 shows only the size message.
- FR-11: Resizing redraws the screen and keeps the selected tab and an open help dialog.
- FR-12: Any command-line argument is an error.
- FR-13: POC does not start when stdin or stdout is not a terminal.
- FR-14: The terminal is restored before the program ends, also after an error.

## Screen text
Fixtures hold the full 80x24 screen as plain text, one line per row:
- [main-80x24.txt](main-80x24.txt): the screen after startup.
- [help-80x24.txt](help-80x24.txt): the same screen with help open.

| Tab | Content panel title | Row 3, from column 3 |
|---|---|---|
| 1 | `Podcasts` | `No podcasts yet` |
| 2 | `My Lists` | `No lists yet` |
| 3 | `YouTube Music` | `No tracks yet` |
| 4 | `Downloads` | `No downloads yet` |

## Acceptance Criteria
"Started" means: an 80x24 terminal, just after startup, no key pressed. Tests compare whole rows; spaces at the end of a row do not count.

- AC-1 (FR-1): Given the app is started, then rows 1 to 24 equal `main-80x24.txt`, and on row 1 only ` 1 Podcasts ` (columns 1 to 12) is in reversed video.
- AC-2 (FR-2, FR-4): Given the app is started, when the user presses `2`, then `3`, then `4`, then `1`, then after each key the content panel title and row 3 show that tab's texts from the table, and only that tab's label is in reversed video.
- AC-3 (FR-3): Given the app is started, when the user presses `Tab` four times, then the selected tabs are My Lists, YouTube Music, Downloads and Podcasts, in that order.
- AC-4 (FR-5): Given the app is started, when the user presses `?`, then rows 1 to 24 equal `help-80x24.txt`.
- AC-5 (FR-6): Given help is open on an 80x24 terminal, when the user presses `?`, then rows 1 to 24 equal `main-80x24.txt`. The same holds for `Esc`.
- AC-6 (FR-7): Given help is open on an 80x24 terminal, when the user presses `2`, `Tab` and `q`, then the app is still running and rows 1 to 24 equal `help-80x24.txt`.
- AC-7 (FR-8): Given the app is started, when the user presses `q`, then the app ends with exit code 0.
- AC-8 (FR-9): Given the app is started, when the user presses `Ctrl+C`, then the app ends with exit code 0. The same holds with help open, and on a 79x24 terminal.
- AC-9 (FR-10): Given a 79x24 terminal, when the app starts, then row 1 is `Terminal too small: 79x24 (need 80x24)` and rows 2 to 24 are empty. On an 80x23 terminal, row 1 is `Terminal too small: 80x23 (need 80x24)` and rows 2 to 23 are empty.
- AC-10 (FR-10): Given a 79x24 terminal with the Podcasts tab selected, when the user presses `2` and `?` and the terminal is then resized to 80x24, then rows 1 to 24 equal `main-80x24.txt`.
- AC-11 (FR-8, FR-10): Given a 79x24 terminal, when the user presses `q`, then the app ends with exit code 0.
- AC-12 (FR-11): Given the app is started and the user has pressed `3`, when the terminal is resized to 100x30, then row 2 starts with `╭ YouTube Music ─` and ends with `╮` at column 100, row 27 starts with `╭ Player ─`, and row 30 is ` ? Help  q Quit`.
- AC-13 (FR-11): Given help is open on an 80x24 terminal, when the terminal is resized to 79x24 and back to 80x24, then rows 1 to 24 equal `help-80x24.txt`.
- AC-14 (FR-12): When the program is run as `poc foo bar`, then stdout is empty, stderr is `poc: unexpected argument: foo` and a newline, and the exit code is 2. This check comes before the terminal check.
- AC-15 (FR-13): Given stdin and stdout are pipes, when the program is run as `poc`, then stdout is empty, stderr is `poc: not a terminal` and a newline, and the exit code is 1.
- AC-16 (FR-14): Given the app is started with a fake terminal that records calls, when the user presses `q`, then the terminal is restored exactly once.
- AC-17 (FR-14): Given the app is started with a fake terminal that records calls, when reading the next key fails with the error `boom`, then the terminal is restored exactly once, after that `poc: boom` and a newline are written to the error output, and the exit code is 1.

## Out of Scope
- Configuration file, themes and languages other than English.
- Lists, selection, adding or removing items.
- Network, downloads, audio, and reading or writing any file, including the log.
- Mouse support.
