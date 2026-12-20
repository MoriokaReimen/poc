---
type: Requirement
title: Feed subscription
description: Subscribe to podcast feeds by URL, browse their episodes and remove them.
status: stable
generated: { by: claude-code/claude-opus-5-5, at: "2026-12-20T11:31:32Z" }
---

# Feed subscription

## Summary
The Podcasts tab lists the subscribed podcasts and their episodes, and `library.json` keeps them between runs. It follows the [app-wide contract](../contract.md) and adds the list, input and confirmation parts that later features reuse.

## Functional Requirements

### Adding
- FR-1: `a` in the podcast list opens an input dialog with the title `Add podcast` for a feed URL.
- FR-2: `Enter` with a text that is not an `http` or `https` URL with a host shows `Invalid feed URL: <text>` and keeps the dialog open. Spaces around the text are ignored. An empty input does nothing.
- FR-3: `Enter` with a URL that is already subscribed closes the dialog and shows `Already subscribed: <title>`.
- FR-4: `Enter` with a new URL closes the dialog, shows `Loading <url>` and loads the feed in the background.
- FR-5: A loaded RSS or Atom feed is added at the end of the list, and `Subscribed: <title>` is shown. A feed without a title uses its URL as title.
- FR-6: Only entries with an audio file become episodes. The episode ID is the ID of the entry, or the audio URL when it has none. An entry without a title uses its audio URL as title.
- FR-7: A feed that cannot be loaded adds nothing and shows `Cannot load <url>: <reason>`. The reason is `HTTP <status>` for an error status, `not an RSS or Atom feed` for other content, `no audio episodes` when FR-6 leaves nothing, and otherwise the message of the HTTP library.
- FR-8: A request fails after 30 seconds, and a feed larger than 20 MB fails.

### Browsing
- FR-9: The podcast list shows one row per podcast: its title, and the number of its episodes as right-hand text.
- FR-10: `Enter` on a podcast shows its episodes with the podcast title as panel title. `Esc` goes back to the podcast list with the same podcast selected.
- FR-11: Episodes are sorted by date, newest first; those without a date come last, in feed order. The right-hand text is the UTC date as `YYYY-MM-DD`, or nothing without a date.

### Removing
- FR-12: `x` on a podcast opens a confirmation dialog with the title `Remove podcast` and the question `Remove "<title>"?`. The question is cut as in C-12 if needed.
- FR-13: Confirming removes the podcast and shows `Removed: <title>`. The selection goes to the next podcast, or to the last one.

### Keeping
- FR-14: Every change is saved to `library.json` at once. A failed save shows `Cannot save library: <reason>`, and POC keeps running.
- FR-15: At startup POC reads `library.json`. A missing file means an empty library.
- FR-16: A library that cannot be read, is not valid, or has a `version` other than 1 stops startup with `poc: <path>: <reason>` and exit code 1. The file is not changed.
- FR-17: Only one POC runs at a time for one data directory. A second one stops with `poc: already running` and exit code 1.
- FR-18: The startup checks run in this order: arguments, configuration, already running, library, terminal.

### Help
- FR-19: The help dialog lists all keys of the table below, also those of features that come later. It is 50 columns wide and 21 rows high.

## File format
`library.json` is one JSON object. Later features add keys; a missing optional key means its default, and an unknown key is ignored.

```json
{
  "version": 1,
  "podcasts": [
    {
      "url": "https://example.com/feed.xml",
      "title": "Example Show",
      "episodes": [
        {
          "id": "ep-2",
          "title": "Second",
          "published": "2026-12-02T08:00:00Z",
          "audio_url": "https://example.com/2.mp3"
        }
      ]
    }
  ]
}
```

`published` is missing when the feed has no date.

## Screen text

| English | Japanese | Simplified Chinese |
|---|---|---|
| `Add podcast` | `ポッドキャストを追加` | `添加播客` |
| `Enter: OK  Esc: Cancel` | `Enter: 決定  Esc: キャンセル` | `Enter: 确定  Esc: 取消` |
| `y: Yes  n: No` | `y: はい  n: いいえ` | `y: 是  n: 否` |
| `Remove podcast` | `ポッドキャストを削除` | `删除播客` |
| `Remove "<title>"?` | `「<title>」を削除しますか?` | `删除“<title>”?` |
| `Invalid feed URL: <text>` | `無効なフィードURL: <text>` | `无效的订阅地址: <text>` |
| `Already subscribed: <title>` | `登録済みです: <title>` | `已订阅: <title>` |
| `Loading <url>` | `読み込み中: <url>` | `正在加载: <url>` |
| `Subscribed: <title>` | `登録しました: <title>` | `订阅成功: <title>` |
| `Cannot load <url>: <reason>` | `読み込めません: <url>: <reason>` | `无法加载 <url>: <reason>` |
| `Removed: <title>` | `削除しました: <title>` | `已删除: <title>` |
| `Cannot save library: <reason>` | `ライブラリを保存できません: <reason>` | `无法保存资料库: <reason>` |
| `not an RSS or Atom feed` | `RSS/Atomフィードではありません` | `不是 RSS 或 Atom 订阅` |
| `no audio episodes` | `音声のエピソードがありません` | `没有音频节目` |

Help dialog, one row per line in this order. Key names start at column 3 of the dialog and descriptions at column 11.

| Key | English | Japanese | Simplified Chinese |
|---|---|---|---|
| `1-4` | `Go to tab` | `タブへ移動` | `转到标签页` |
| `Tab` | `Next tab` | `次のタブ` | `下一个标签页` |
| `j/k` | `Move down/up` | `下へ/上へ移動` | `向下/向上移动` |
| `Enter` | `Open or play` | `開く・再生` | `打开或播放` |
| `Esc` | `Close or go back` | `閉じる・戻る` | `关闭或返回` |
| `a` | `Add` | `追加` | `添加` |
| `x` | `Remove` | `削除` | `删除` |
| `d` | `Download` | `ダウンロード` | `下载` |
| `Space` | `Pause or resume` | `一時停止・再開` | `暂停或继续` |
| `h/l` | `Back 10 s/forward 30 s` | `10秒戻る/30秒進む` | `后退10秒/前进30秒` |
| `-/+` | `Volume` | `音量` | `音量` |
| `</>` | `Speed` | `速度` | `速度` |
| `p` | `Add to a list` | `リストに追加` | `加入列表` |
| `J/K` | `Move item down/up` | `項目を下へ/上へ` | `下移/上移项目` |
| `e` | `Rename list` | `リスト名を変更` | `重命名列表` |
| `r` | `Check for updates` | `更新を確認` | `检查更新` |
| `?` | `Open or close help` | `ヘルプを開く・閉じる` | `打开或关闭帮助` |
| `q` | `Quit` | `終了` | `退出` |
| `Ctrl+C` | `Quit` | `終了` | `退出` |

## Acceptance Criteria
"Library A" holds two podcasts: `Alpha` (`https://a.example/feed`, 3 episodes) and `Beta` (`https://b.example/feed`, 1 episode). The terminal is 80x24, the language is English, and the app has just started, unless stated. Feeds come from a fake; a test delivers the result of a load as an event.

- AC-1 (FR-1): Given an empty library, when the user presses `a`, then a dialog with the title `Add podcast` covers columns 11 to 70 of rows 11 to 14, and row 13 has `Enter: OK  Esc: Cancel` from column 13. `Esc` closes it and the screen equals `specs/app-shell/main-80x24.txt`.
- AC-2 (FR-2): Given the dialog is open, when the user types `abc` and presses `Enter`, then row 24 is ` Invalid feed URL: abc`, the dialog is still open with the input `abc`, and nothing is requested. The same holds for `ftp://a.example/x` and `https://`. With an empty input nothing happens.
- AC-3 (FR-3): Given library A, when the user adds `https://a.example/feed`, then row 24 is ` Already subscribed: Alpha`, the dialog is closed and nothing is requested.
- AC-4 (FR-4, FR-5, FR-6): Given an empty library, when the user adds ` https://c.example/rss ` and the server returns `feed.xml` (below), then row 24 is first ` Loading https://c.example/rss` and then ` Subscribed: Gamma 日本語`, and row 3 has that title from column 5 and `3` at column 78.
- AC-5 (FR-5): Given an empty library, when the user adds a URL that returns `atom.xml`, then the podcast `Delta` with 1 episode is added.
- AC-6 (FR-7): Given an empty library, when the user adds `https://c.example/rss` and the server answers with status 404, then row 24 is ` Cannot load https://c.example/rss: HTTP 404` and row 3 has `No podcasts yet`. With the content `<html></html>` the reason is `not an RSS or Atom feed`; with a feed that has no audio it is `no audio episodes`.
- AC-7 (FR-9): Given library A, then row 3 has `Alpha` from column 5 and `3` at column 78 and is in reversed video from column 3 to 78, and row 4 has `Beta` from column 5 and `1` at column 78.
- AC-8 (FR-10, FR-11): Given the podcast of AC-4 is selected, when the user presses `Enter`, then the panel title is `Gamma 日本語`, row 3 is the newest episode `Third` with `2026-12-03` in columns 69 to 78, row 4 is `First` with `2026-12-01`, and row 5 is `No date` without a date. `Esc` shows the podcast list again.
- AC-9 (C-5): Given library A, when the user presses `j`, `j` and `k`, then the selected rows are 4, 4 and 3. With 30 podcasts, after 20 times `j` the selected podcast is visible.
- AC-10 (FR-12): Given library A, when the user presses `x`, then the dialog has the title `Remove podcast`, row 12 has `Remove "Alpha"?` from column 13 and row 13 has `y: Yes  n: No`. After `n` both podcasts are still listed.
- AC-11 (FR-13, FR-14): Given library A, when the user presses `x` and `y`, then row 24 is ` Removed: Alpha`, row 3 is `Beta` and is selected, and the saved `library.json` holds only `Beta`.
- AC-12 (FR-14, FR-15): Given the podcast of AC-4 was added, when the app is started again with the same data directory, then it lists the same podcast and episodes.
- AC-13 (FR-14): Given saving fails with the error `disk full`, when the user removes `Alpha`, then row 24 is ` Cannot save library: disk full` and the app is still running.
- AC-14 (FR-16): Given `library.json` is `{"version": 2}`, when the program runs, then stderr is `poc: <path>: unsupported version 2`, the exit code is 1 and the file is unchanged. Given it is `{`, then stderr is one line that starts with `poc: <path>: ` and the exit code is 1.
- AC-15 (FR-17): Given another process holds the lock of the data directory, when the program runs, then stderr is `poc: already running` and the exit code is 1.
- AC-16 (FR-19): Given an empty library, when the user presses `?`, then the dialog covers columns 16 to 65 of rows 2 to 22, and rows 1 to 24 equal [help-80x24.txt](help-80x24.txt). In Japanese and Chinese the descriptions are those of the table.
- AC-17 (C-2, C-3): Given the dialog of AC-1 is open, when the user types `q?1` and presses `Backspace`, then the input is `q?` and the app is still running.
- AC-18 (C-26, C-27): Given a feed whose title holds an escape character and a line break, when it is added, then the title on the screen has spaces in their place. Given a load fails at 2026-12-20T10:00:00Z, then the log file ends with the line `2026-12-20T10:00:00Z Cannot load <url>: HTTP 404`.
- AC-19 (C-16): Given a load has not finished, when the user presses `2`, then the My Lists tab is shown.

Fixtures: [feed.xml](feed.xml) is RSS with the title `Gamma 日本語` and, in this order, `First` (2026-12-01), `No date`, `Text only` (no audio) and `Third` (2026-12-03). [atom.xml](atom.xml) is Atom with the title `Delta` and one audio entry.

## Effect on existing specs and tests
- FR-19 replaces the help dialog of `app-shell` (its size and rows). Overrides `app-shell` AC-4, AC-5, AC-6 and AC-13: they now compare with [help-80x24.txt](help-80x24.txt) of this directory instead of the fixture of `app-shell`.
- The `ui-language` texts `Close` and the old help rows are no longer used.
- Every test that runs the program must set `XDG_CONFIG_HOME`, `XDG_DATA_HOME` and `XDG_STATE_HOME` to temporary directories.

## Out of Scope
- Searching for podcasts, feeds with a login, and OPML import.
- Showing episode descriptions.
- Refreshing a feed (`feed-update-check`).
