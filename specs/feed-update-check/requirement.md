---
type: Requirement
title: Feed update check
description: Look for new episodes at startup, at a fixed interval and by key.
status: stable
generated: { by: claude-code/claude-opus-5-5, at: "2026-12-20T11:33:22Z" }
---

# Feed update check

## Summary
POC loads the subscribed feeds again in the background and marks the episodes that are new. It follows the [app-wide contract](../contract.md).

## Settings

| Key | Values | Default |
|---|---|---|
| `[update]` `on_startup` | `true`, `false` | `true` |
| `[update]` `interval_minutes` | whole number from 0 to 10080; 0 turns the timer off | `60` |

## Functional Requirements
- FR-1: POC checks all feeds at startup when `on_startup` is `true`, every `interval_minutes` after the last check started, and when the user presses `r` in any tab.
- FR-2: While a check is running, another one does not start. With no podcasts, nothing happens.
- FR-3: At most four feeds are loaded at the same time. The limits of `feed-subscription` FR-8 apply.
- FR-4: An episode whose ID is not yet known is added to its podcast and marked as new. The order is that of `feed-subscription` FR-11.
- FR-5: A known episode gets its title, date and audio URL from the feed. Its file, position, played time and mark stay as they are.
- FR-6: Episodes that are no longer in the feed stay. The title of the podcast is updated; an empty title or a feed without audio changes nothing.
- FR-7: A new episode has the marker `•`. A podcast with at least one new episode has it too.
- FR-8: The marks of a podcast are removed when the user leaves its episode list with `Esc`. The mark of one episode is also removed when it starts to play.
- FR-9: A check started with `r` shows `Checking for updates`, and at its end `New episodes: <n>`, also when `<n>` is 0.
- FR-10: An automatic check shows only `New episodes: <n>`, and only when `<n>` is not 0.
- FR-11: A feed that fails shows `Cannot update <title>: <reason>` with the reasons of `feed-subscription` FR-7. It keeps its episodes, and the other feeds go on. When a feed failed, the final message of FR-9 and FR-10 is not shown.
- FR-12: The selection stays on the same podcast and the same episode when the lists change.
- FR-13: A result for a podcast that was removed in the meantime is ignored.

## File format
In `library.json`, a new episode has `"new": true`.

## Screen text

| English | Japanese | Simplified Chinese |
|---|---|---|
| `Checking for updates` | `更新を確認しています` | `正在检查更新` |
| `New episodes: <n>` | `新しいエピソード: <n>` | `新节目: <n>` |
| `Cannot update <title>: <reason>` | `更新できません: <title>: <reason>` | `无法更新 <title>: <reason>` |

## Acceptance Criteria
The library holds `Alpha` with `E1` and `Beta` with `B1`. The terminal is 80x24. Feeds and the clock are fakes, and the test delivers results and the passing of time as events. `on_startup` is `false` unless stated.

- AC-1 (FR-1, FR-9): When the user presses `r`, then both feeds are requested and row 24 is ` Checking for updates`. When `Alpha` returns `E1` and the new `E2` and `Beta` returns only `B1`, then row 24 is ` New episodes: 1`.
- AC-2 (FR-4, FR-7): After AC-1, row 3 has `•` at column 3, `Alpha` from column 5 and `2` at column 78; row 4 has no marker. In the episode list of `Alpha`, only `E2` has the marker.
- AC-3 (FR-8): After AC-1, when the user opens `Alpha` and presses `Esc`, then row 3 has no marker, also after a restart.
- AC-4 (FR-1): Given `on_startup` is `true`, when the app starts, then both feeds are requested and row 24 is ` ? Help  q Quit`. Given it is `false`, then nothing is requested.
- AC-5 (FR-1): Given `interval_minutes = 60` and no check so far, when 59 minutes have passed since the start, then nothing is requested; at 60 minutes both feeds are. Given 0, then nothing is requested after 24 hours.
- AC-6 (FR-2): Given a check is running, when the user presses `r`, then nothing more is requested.
- AC-7 (FR-9, FR-10): When a check by `r` finds nothing, then row 24 is ` New episodes: 0`. When an automatic check finds nothing, then row 24 does not change.
- AC-8 (FR-11): When `Alpha` fails with status 500 and `Beta` returns a new episode, then row 24 is ` Cannot update Alpha: HTTP 500`, `Alpha` still has `E1` and `Beta` has the marker.
- AC-9 (FR-5, FR-6): Given `E1` is downloaded with the position 30, when the feed returns `E1` with the title `E1 fixed`, then the title changes and the file and position stay. When the feed no longer has `E1`, it stays in the list.
- AC-10 (FR-12): Given the episode list of `Alpha` is open with `E1` selected on row 3, when a check adds the newer `E2`, then row 3 is `E2`, and `E1` on row 4 is selected.
- AC-11 (FR-13): Given a check is running, when the user removes `Alpha` and its result arrives, then `Alpha` is not added again.
- AC-12 (FR-3): Given ten podcasts, when a check starts, then at most four loads run at once, and all ten are done in the end.
- AC-13 (settings): Given `config.toml` has the lines `[update]` and `interval_minutes = 20000`, when the program runs, then stderr is `poc: <path>:2: interval_minutes must be 0 to 10080` and the exit code is 1.

## Out of Scope
- Downloading new episodes automatically, and desktop notifications.
- A different interval for each podcast.
- Conditional requests (`ETag`, `If-Modified-Since`).
