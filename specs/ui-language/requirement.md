---
type: Requirement
title: UI language
description: Show the interface in English, Japanese or Simplified Chinese.
status: stable
generated: { by: claude-code/claude-opus-5-5, at: "2026-12-20T11:31:32Z" }
---

# UI language

## Summary
Every screen text exists in three languages, and the user chooses one in `config.toml` or lets the system locale decide. It follows the [app-wide contract](../contract.md).

## Settings

| Key | Values | Default |
|---|---|---|
| `language` | `"auto"`, `"en"`, `"ja"`, `"zh-CN"` | `"auto"` |

## Functional Requirements
- FR-1: `language` selects the language of every screen text.
- FR-2: `"auto"` uses the first of the variables `LC_ALL`, `LC_MESSAGES` and `LANG` that is set and not empty. A value that starts with `ja` gives Japanese, one that starts with `zh` gives Simplified Chinese, and every other value, or no value, gives English.
- FR-3: The screen texts are those in the table below. Later specs add their own texts in all three languages.
- FR-4: Texts with full-width characters are placed by their width in terminal cells: borders stay aligned, and in the help dialog every description starts at the same column.
- FR-5: Text on stderr stays English (C-13).

## Screen text

| English | Japanese | Simplified Chinese |
|---|---|---|
| `Podcasts` | `ポッドキャスト` | `播客` |
| `My Lists` | `マイリスト` | `我的列表` |
| `YouTube Music` | `YouTube Music` | `YouTube Music` |
| `Downloads` | `ダウンロード` | `下载` |
| `No podcasts yet` | `ポッドキャストはまだありません` | `还没有播客` |
| `No lists yet` | `リストはまだありません` | `还没有列表` |
| `No tracks yet` | `曲はまだありません` | `还没有曲目` |
| `No downloads yet` | `ダウンロードはまだありません` | `还没有下载` |
| `Player` | `プレーヤー` | `播放器` |
| `Nothing is playing` | `再生していません` | `未在播放` |
| ` ? Help  q Quit` | ` ? ヘルプ  q 終了` | ` ? 帮助  q 退出` |
| `Help` | `ヘルプ` | `帮助` |
| `Go to tab` | `タブへ移動` | `转到标签页` |
| `Next tab` | `次のタブ` | `下一个标签页` |
| `Open or close help` | `ヘルプを開く・閉じる` | `打开或关闭帮助` |
| `Close` | `閉じる` | `关闭` |
| `Quit` | `終了` | `退出` |
| `Terminal too small: <W>x<H> (need 80x24)` | `端末が小さすぎます: <W>x<H> (80x24 が必要)` | `终端太小: <W>x<H> (需要 80x24)` |

## Acceptance Criteria
The terminal is 80x24 unless stated. Columns are terminal cells.

- AC-1 (FR-1, FR-3): Given `language = "ja"`, when the app starts, then row 1 is ` 1 ポッドキャスト │ 2 マイリスト │ 3 YouTube Music │ 4 ダウンロード`, row 3 has `ポッドキャストはまだありません` from column 3, the player panel has the title `プレーヤー` and the text `再生していません`, and row 24 is ` ? ヘルプ  q 終了`.
- AC-2 (FR-1, FR-3): Given `language = "zh-CN"`, when the app starts, then row 1 is ` 1 播客 │ 2 我的列表 │ 3 YouTube Music │ 4 下载`, row 3 has `还没有播客` from column 3, the player panel has the title `播放器` and the text `未在播放`, and row 24 is ` ? 帮助  q 退出`.
- AC-3 (FR-1): Given `language = "en"`, when the app starts, then rows 1 to 24 equal `specs/app-shell/main-80x24.txt`.
- AC-4 (FR-3, FR-4): Given `language = "ja"`, and then `"zh-CN"`, when the user visits each tab, then the panel title and row 3 are those of the table, and `╮` is at column 80 of row 2 and `│` at column 80 of row 3.
- AC-5 (FR-3, FR-4): Given `language = "ja"`, when the user presses `?`, then the dialog title is `ヘルプ`, every key name of the English dialog is shown, every description is in Japanese and starts at the same column, and the right border of the dialog is at the same column on each of its rows.
- AC-6 (FR-2): Given `language = "auto"`, then these values give these languages: `LC_ALL=ja_JP.UTF-8` with `LANG=en_US.UTF-8` gives Japanese; `LC_ALL` empty with `LC_MESSAGES=zh_CN.UTF-8` gives Chinese; only `LANG=ja_JP.UTF-8` gives Japanese; `LANG=zh_TW.UTF-8` gives Chinese; `LANG=fr_FR.UTF-8`, `LANG=C` and no variable give English.
- AC-7 (FR-3): Given `language = "ja"` and a 79x24 terminal, then row 1 is `端末が小さすぎます: 79x24 (80x24 が必要)`. With `"zh-CN"` it is `终端太小: 79x24 (需要 80x24)`.
- AC-8 (FR-1): Given `config.toml` has the one line `language = "fr"`, when the program runs, then stderr is one line that starts with `` poc: <path>:1: unknown variant `fr` `` and the exit code is 1.
- AC-9 (FR-5): Given `LANG=ja_JP.UTF-8`, when the program is run as `poc foo`, then stderr is `poc: unexpected argument: foo`.

## Out of Scope
- Traditional Chinese and other languages.
- Changing the language while POC runs.
- Translating titles, server messages or library messages.
