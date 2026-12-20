---
type: Requirement
title: About tab
description: Add a fifth tab with the version, file locations, yt-dlp status, a library summary and a chart of listening time.
status: stable
generated: { by: claude-code/claude-opus-5-5, at: "2026-12-20T22:11:56Z" }
---

# About tab

## Summary
A fifth tab tells the user which version of POC runs, where its files are, whether `yt-dlp` is available, what the library holds and how much they listened in the last two weeks. It follows the [app-wide contract](../contract.md).

## Functional Requirements

### Tab
- FR-1: The tab bar has a fifth tab `About` after `Downloads`. `5` selects it, and `Tab` goes from Downloads to About and from About to Podcasts. Overrides `app-shell` FR-2 and FR-3 and C-1 for the number of tabs. The help dialog row `1-4` becomes `1-5`.
- FR-2: The About tab has no list and no selection. Its status line hints are only ` ? Help  q Quit` (`easy-controls` FR-2).

### Content
The content starts at row 3, column 3. Text that is too wide is cut as in C-12.
- FR-3: Row 3 is `POC <version>`, where `<version>` is the version of the package (`0.1.0`). Row 4 is the description `Podcast player for the terminal`.
- FR-4: Rows 6 to 9 show `Config`, `Library`, `Media` and `Log` from column 3 and the full path of that file or directory (C-18) from column 14.
- FR-5: Row 10 shows `yt-dlp` from column 3 and from column 14 the first line of the output of `yt-dlp --version`. POC runs it once at startup in the background, with the same program lookup as `youtube-music-download`. Until it answers the text is `checking…`. When the program cannot be started it is `not found`; when it fails or has not answered after 20 seconds it is `unknown`.
- FR-6: Row 12 is `Podcasts <n>  Episodes <n>  Tracks <n>  Lists <n>  Files <n> MB`: the subscribed podcasts, their episodes, the tracks of the YouTube Music tab, the my lists, and the total size of all downloaded files, rounded up (1 MB is 1,000,000 bytes).
- FR-7: Row 14 is `Listening, last 14 days (max <n> min)`, where `<n>` is the highest daily listening time of the chart in whole minutes, rounded down.
- FR-8: Rows 15 to 18 hold a bar chart of 14 bars, one per day, the oldest at the left and today at the right. Bar `k` (0 to 13) uses the columns `3+4k` to `5+4k`. Its height is the listening time of that day divided by the highest one, in 32 eighths of the 4 rows, rounded up; a day without listening has no bar. Full rows are `█`, the top row of a bar uses `▁` to `▇` for a part, and the rest are spaces.
- FR-9: Row 19 shows the day of the month of each bar, two digits right-aligned in its columns (`20` at columns `4+4k` to `5+4k`).

### Listening time
- FR-10: While an item plays, POC counts the time that passes, whatever the speed, and adds it to the local date (time zone of the computer) on which it passes. Paused time does not count.
- FR-11: The listening time is saved in `library.json` when positions are saved (`audio-playback` FR-10). Days that are more than 30 days before today are removed when saving.

## File format
`library.json` has `"listening": { "<YYYY-MM-DD>": <seconds>, ... }`. It is left out while it is empty.

## Screen text

| English | Japanese | Simplified Chinese |
|---|---|---|
| `About` | `情報` | `关于` |
| `Podcast player for the terminal` | `ターミナルで使うポッドキャストプレーヤー` | `终端播客播放器` |
| `Config` | `設定` | `配置` |
| `Library` | `ライブラリ` | `媒体库` |
| `Media` | `メディア` | `媒体` |
| `Log` | `ログ` | `日志` |
| `checking…` | `確認中…` | `检查中…` |
| `not found` | `見つかりません` | `未找到` |
| `unknown` | `不明` | `未知` |
| `Podcasts <n>  Episodes <n>  Tracks <n>  Lists <n>  Files <n> MB` | `ポッドキャスト <n>  エピソード <n>  曲 <n>  リスト <n>  ファイル <n> MB` | `播客 <n>  单集 <n>  曲目 <n>  列表 <n>  文件 <n> MB` |
| `Listening, last 14 days (max <n> min)` | `再生時間 直近14日 (最大 <n> 分)` | `收听时间，最近 14 天 (最多 <n> 分钟)` |

`POC`, `yt-dlp` and the version are the same in every language.

## Acceptance Criteria
The terminal is 80x24, the theme is `dark`, the clock is a fake at 2026-12-20T10:00:00 local time, and the app uses an in-memory screen, unless stated.

- AC-1 (FR-1): When the app starts, then row 1 is ` 1 Podcasts │ 2 My Lists │ 3 YouTube Music │ 4 Downloads │ 5 About` and the whole screen equals `specs/about-tab/main-80x24.txt`. `5` selects About, and `Tab` from Downloads selects About, then Podcasts.
- AC-2 (FR-1): When the user presses `?`, the screen equals `specs/about-tab/help-80x24.txt`.
- AC-3 (FR-2, FR-3): Given the About tab, row 2 starts with `╭ About ─`, row 3 is `POC 0.1.0` from column 3, row 4 is `Podcast player for the terminal`, and row 24 is ` ? Help  q Quit`.
- AC-4 (FR-4): Given `XDG_CONFIG_HOME=/c`, `XDG_DATA_HOME=/d` and `XDG_STATE_HOME=/s`, rows 6 to 9 are `Config` + `/c/poc/config.toml`, `Library` + `/d/poc/library.json`, `Media` + `/d/poc/media`, `Log` + `/s/poc/poc.log`, each path from column 14.
- AC-5 (FR-5): Given a fake `yt-dlp` that prints `2026.12.12`, row 10 is `yt-dlp` and `2026.12.12` from column 14 once it answered, and `checking…` before. Given no `yt-dlp`, it is `not found`; given one that exits with 1, it is `unknown`.
- AC-6 (FR-6): Given 2 podcasts with 3 and 4 episodes, 1 track, 2 lists and downloaded files of 1,500,000 bytes in all, row 12 is `Podcasts 2  Episodes 7  Tracks 1  Lists 2  Files 2 MB`.
- AC-7 (FR-7, FR-8, FR-9): Given the listening times 2026-12-07: 0 s, 2026-12-08: 525 s, 2026-12-19: 2,400 s and 2026-12-20: 300 s, row 14 is `Listening, last 14 days (max 40 min)`; the bar of 2026-12-19 (columns 51 to 53) is `███` in rows 15 to 18; the bar of 2026-12-08 (columns 7 to 9) has 7 eighths: rows 15 to 17 are spaces and row 18 is `▇▇▇`; the bar of 2026-12-20 (columns 55 to 57) has 4 eighths: row 18 is `▄▄▄`; columns 3 to 5 are spaces in rows 15 to 18; row 19 has `07` at columns 4 to 5 and `20` at columns 56 to 57.
- AC-8 (FR-10): Given `E1` plays at 2.0x for 90 seconds, is paused for 60 seconds and plays for 30 seconds more, the listening time of 2026-12-20 grows by 120 seconds.
- AC-9 (FR-10): Given `E1` plays from 23:59:30 to 00:00:30 local time, 30 seconds count for each of the two dates.
- AC-10 (FR-11): Given `library.json` has listening times for 2026-11-19 and 2026-11-20, when the library is saved on 2026-12-20, then 2026-11-19 is removed and 2026-11-20 is kept.
- AC-11 (FR-7): Given no listening times, row 14 is `Listening, last 14 days (max 0 min)` and rows 15 to 18 are empty.
- AC-12 (FR-1): Given `language = "ja"` and `theme = "scifi"`, row 1 has the five tabs and no banner (`scifi-theme` FR-6), because the tabs end at column 76.

## Effect on existing tests
- `specs/about-tab/main-80x24.txt` and `specs/about-tab/help-80x24.txt` replace the fixtures of `easy-controls`.
- Tests that compare row 1, or expect `Tab` to go from Downloads to Podcasts, now expect the fifth tab.

## Out of Scope
- Checking for newer versions of POC, and updating `yt-dlp`.
- Listening statistics per podcast, or for more than 14 days on screen.
