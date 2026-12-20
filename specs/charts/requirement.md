---
type: Requirement
title: Charts
description: Show a live sound meter in the player, and download speed, download progress and storage use as charts.
status: stable
generated: { by: claude-code/claude-opus-5-5, at: "2026-12-20T22:11:56Z" }
---

# Charts

## Summary
Charts show real data at a glance: a sound meter of what is playing, the download speed of the last 50 seconds, a progress bar for each download and how much of the auto-delete size limit the downloads use. It follows the [app-wide contract](../contract.md).

## Functional Requirements

### Sound meter
- FR-1: While an item plays, the top border of the player panel (row `H`-3) shows a sound meter of 16 cells at columns `W`-18 to `W`-3, with a space on each side. While paused or with nothing loaded, the border looks as before.
- FR-2: Each cell is one frequency band of the sound that plays, after the speed change and before the volume. The 16 bands are spaced evenly on a logarithmic scale from 60 Hz to 16,000 Hz.
- FR-3: A band level from -60 dB to 0 dB (0 dB is the loudest possible sample) is shown in 9 steps: a space below -60 dB, then `▁ ▂ ▃ ▄ ▅ ▆ ▇ █`, each step 7.5 dB, with `█` from -7.5 dB on.
- FR-4: The meter is updated at least 10 times per second while playing. In the `scifi` theme it is RGB(255, 43, 214); otherwise it has the accent color.

### Downloads tab
- FR-5: In the Downloads tab the list uses the rows 3 to `H`-8. Row `H`-7 is empty. Rows `H`-6 and `H`-5 hold the speed and storage charts. Overrides the list height of `episode-download` FR-10.
- FR-6: Row `H`-6 shows `Speed` from column 3, a sparkline of 50 cells at columns 12 to 61 and the current speed, which ends at column `W`-2.
- FR-7: The sparkline has one cell per second for the last 50 seconds, the newest at the right. A cell is the number of bytes that all downloads received in that second. The highest value of the 50 is `█`; a value above 0 has `▁` to `█` in proportion to it, rounded up to the next eighth; 0 is a space.
- FR-8: The current speed is the value of the last full second: `<n> KB/s` below 1,000,000 bytes per second (1 KB is 1,000 bytes, rounded down), otherwise `<n.n> MB/s` (1 MB is 1,000,000 bytes, rounded down to one decimal).
- FR-9: Row `H`-5 shows `Storage` from column 3. When auto-delete is enabled and `max_total_mb` is above 0, a gauge of 40 cells follows at columns 12 to 51, with `▰` for the used part (the total size divided by the limit, in 40ths, rounded down, at most 40) and `▱` for the rest, then two spaces and `<n> MB / <m> MB`. Otherwise `<n> MB` follows from column 12. `<n>` is the total size of all downloaded files, rounded up.
- FR-10: The right-hand text of a running download in the Downloads tab is `↓ `, a gauge of 10 cells (`▰` for every full 10 %, `▱` for the rest), a space and `<n>%`. When the size is unknown it stays `↓ <n> MB`. Overrides `scifi-theme` FR-10 for these rows only.

## Screen text

| English | Japanese | Simplified Chinese |
|---|---|---|
| `Speed` | `速度` | `速度` |
| `Storage` | `容量` | `存储` |

## Acceptance Criteria
The terminal is 80x24, the theme is `dark` and the app uses an in-memory screen, unless stated. Sound levels and seconds come from the test, not from a real device or clock.

- AC-1 (FR-1, FR-3): Given `E1` plays and the 16 band levels are -70, -60, -52.5, -45, -37.5, -30, -22.5, -15, -7.5, 0, -61, -59, -8, -7, -3, -100 dB, then row 21 has `╭ Player ` at columns 1 to 9, columns 61 and 78 are spaces, columns 62 to 77 are ` ▁▂▃▄▅▆▇██ ▁▇██ `, column 79 is `─` and column 80 is `╮`.
- AC-2 (FR-1): Given `E1` is paused, row 21 is `╭ Player ` followed by `─` up to `╮` at column 80.
- AC-3 (FR-2): Given a sine tone of 1,000 Hz at -6 dB plays, the cell of the band that holds 1,000 Hz is `█` and no other cell is above `▃`.
- AC-4 (FR-4): Given `E1` plays, the band levels reach App at least 10 times in one second.
- AC-5 (FR-5, FR-6, FR-8, FR-9): Given the Downloads tab, no downloads, the defaults (limit 5000 MB) and one downloaded file of 1,200,000,000 bytes, then row 17 is empty, row 18 is `Speed` from column 3 and `0 KB/s` ending at column 78, and row 19 has `Storage` from column 3, 9 `▰` and 31 `▱` at columns 12 to 51, and `  1200 MB / 5000 MB` from column 52.
- AC-6 (FR-7): Given the seconds so far received 0, 1,000, 2,000, 4,000 and 8,000 bytes, then columns 57 to 61 of row 18 are ` ▁▂▄█` and row 18 ends with `8 KB/s`.
- AC-7 (FR-8): Given the last second received 1,250,000 bytes, row 18 ends with `1.2 MB/s`.
- AC-8 (FR-9): Given `max_total_mb = 0`, row 19 is `Storage` from column 3 and `1200 MB` from column 12.
- AC-9 (FR-9): Given the files use 6,000 MB and the limit is 5,000 MB, the gauge is 40 `▰`.
- AC-10 (FR-10): Given `E2` is downloading at 45 %, its row in the Downloads tab ends with `↓ ▰▰▰▰▱▱▱▱▱▱ 45%` at column 78; given its size is unknown and 3,000,000 bytes arrived, it ends with `↓ 3 MB`.
- AC-11 (FR-5): Given 20 downloaded files, the Downloads tab shows the first 14 rows of the list on rows 3 to 16, and the selection scrolls within them.
- AC-12 (FR-6, FR-9): Given `language = "zh-CN"`, row 18 starts with `│ 速度` and row 19 with `│ 存储`.

## Effect on existing tests
- Tests of the Downloads tab that rely on 17 visible list rows now have 14.

## Out of Scope
- Charts in other tabs, history of more than 50 seconds, and saving the speed history.
- A sound meter for the system sound, or while paused.
