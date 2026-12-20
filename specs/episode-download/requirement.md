---
type: Requirement
title: Episode download
description: Download episodes in the background, several at once, with progress.
status: stable
generated: { by: claude-code/claude-opus-5-5, at: "2026-12-20T11:31:32Z" }
---

# Episode download

## Summary
`d` saves the audio file of an episode to disk. Several downloads run at the same time, and the Downloads tab shows them all. It follows the [app-wide contract](../contract.md).

## Settings

| Key | Values | Default |
|---|---|---|
| `[download]` `parallel` | whole number from 1 to 10 | `3` |

## Functional Requirements

### Downloading
- FR-1: `d` on an episode that is not downloaded, queued or downloading adds it to the queue. Otherwise it does nothing.
- FR-2: At most `parallel` downloads run at once. The others wait and start in the order they were requested.
- FR-3: The audio goes to a file with the ending `.part` in the media directory. When it is complete, the file gets its final name. The name is unique per episode and contains only `a`-`z`, `0`-`9`, `-` and `.`; it never contains text from the feed, except a known ending (`mp3`, `m4a`, `mp4`, `aac`, `ogg`, `flac`, `wav`, `opus`).
- FR-4: A finished download is saved in the library, and `Downloaded: <title>` is shown.
- FR-5: A failed download deletes its `.part` file and shows `Cannot download <title>: <reason>`. The reason is `HTTP <status>` for an error status, `incomplete file` when fewer bytes arrive than announced, and otherwise the message of the library or the system. Other downloads go on.
- FR-6: A download fails when no data arrives for 30 seconds. There is no limit on the total time.
- FR-7: Quitting does not wait for downloads. At startup POC deletes all `.part` files in the media directory; unfinished downloads do not start again.
- FR-8: At startup, an episode whose file is missing on disk counts as not downloaded.

### Showing
- FR-9: The right-hand text of an episode row is its state, two spaces and the date. The state is `queued`, the progress as `<n>%` (or `<n> MB` when the size is unknown), `failed`, `downloaded`, or nothing.
- FR-10: The Downloads tab lists running downloads, then queued ones, then failed ones, each in the order they were requested, then downloaded files, the newest first. The right-hand text is the state; for a downloaded file it is the size as `<n> MB`, rounded up (1 MB is 1,000,000 bytes).

### Removing
- FR-11: `x` in the Downloads tab on a running, queued or failed download cancels or forgets it at once, without confirmation, deletes its `.part` file and shows `Cancelled: <title>`. Overrides contract C-1 for the confirmation, because nothing finished is lost.
- FR-12: `x` in the Downloads tab on a downloaded file opens a confirmation dialog with the title `Delete file` and the question `Delete the file of "<title>"?`. Confirming deletes the file and shows `Deleted: <title>`. The episode stays in its podcast.
- FR-13: Removing a podcast also cancels its downloads and deletes its files. If it has downloaded files, the question is `Remove "<title>" and its <n> files?`.
- FR-14: A file that cannot be deleted shows `Cannot delete <title>: <reason>` and stays listed. If it belongs to a podcast that is being removed, the podcast is removed anyway.

## File format
In `library.json`, a downloaded episode has `"file": "<name in the media directory>"`, `"size": <bytes>` and `"downloaded_at": "<UTC time>"`. POC ignores a `file` that contains `/` or is `..`, so it can never touch a file outside the media directory.

## Screen text

| English | Japanese | Simplified Chinese |
|---|---|---|
| `queued` | `待機中` | `排队中` |
| `failed` | `失敗` | `失败` |
| `downloaded` | `保存済み` | `已下载` |
| `Downloaded: <title>` | `ダウンロードしました: <title>` | `下载完成: <title>` |
| `Cannot download <title>: <reason>` | `ダウンロードできません: <title>: <reason>` | `无法下载 <title>: <reason>` |
| `incomplete file` | `ファイルが不完全です` | `文件不完整` |
| `Cancelled: <title>` | `キャンセルしました: <title>` | `已取消: <title>` |
| `Delete file` | `ファイルを削除` | `删除文件` |
| `Delete the file of "<title>"?` | `「<title>」のファイルを削除しますか?` | `删除“<title>”的文件?` |
| `Deleted: <title>` | `ファイルを削除しました: <title>` | `文件已删除: <title>` |
| `Remove "<title>" and its <n> files?` | `「<title>」と<n>個のファイルを削除しますか?` | `删除“<title>”和它的 <n> 个文件?` |
| `Cannot delete <title>: <reason>` | `削除できません: <title>: <reason>` | `无法删除 <title>: <reason>` |

## Acceptance Criteria
The library holds the podcast `Alpha` with the episodes `E1` (2026-12-05) to `E5` (2026-12-01), none downloaded. The terminal is 80x24 and its episode list is open, so `E1` is on row 3. Downloads come from a fake; the test delivers progress, success and failure as events. The media directory is a temporary directory.

- AC-1 (FR-1, FR-9): When the user presses `d`, and 250 of 1000 bytes have arrived, then row 3 ends with `25%  2026-12-05` at column 78. When 2,500,000 bytes of an unknown size have arrived, it ends with `2 MB  2026-12-05`.
- AC-2 (FR-3, FR-4, FR-9): When that download finishes, then row 3 ends with `downloaded  2026-12-05`, row 24 is ` Downloaded: E1`, the media directory holds exactly one file, without the ending `.part`, and `library.json` names it.
- AC-3 (FR-2): When the user requests all five episodes, then the first three are running and `E4` and `E5` show `queued`. When one finishes, `E4` starts. With `parallel = 1` only `E1` is running.
- AC-4 (FR-5): Given two running downloads, when the first fails with status 500, then row 24 is ` Cannot download E1: HTTP 500`, row 3 shows `failed`, its `.part` file is gone and the second still runs. `d` on `E1` requests it again.
- AC-5 (FR-5): When the server announces 1000 bytes and closes after 400, then the reason is `incomplete file`. This test uses a local HTTP server on `127.0.0.1` and the real download code.
- AC-6 (FR-10): Given `E1` is downloaded with 1,200,000 bytes, `E2` failed, `E3` is running at 10% and `E4` is queued, when the user presses `4`, then rows 3 to 6 are `E3` `10%`, `E4` `queued`, `E2` `failed` and `E1` `2 MB`.
- AC-7 (FR-11): Given `E3` is running and selected in the Downloads tab, when the user presses `x`, then row 24 is ` Cancelled: E3`, no dialog opens and its `.part` file is deleted. A result that arrives later for it changes nothing.
- AC-8 (FR-12): Given `E1` is downloaded and selected in the Downloads tab, when the user presses `x`, then the question is `Delete the file of "E1"?`. After `y` the file is gone, row 24 is ` Deleted: E1` and the tab shows `No downloads yet`.
- AC-9 (FR-13): Given `E1` and `E2` are downloaded and `E3` is running, when the user removes the podcast, then the question is `Remove "Alpha" and its 2 files?`, and after `y` the media directory is empty.
- AC-10 (FR-7, FR-8): Given the media directory holds `x.part` and the library names a missing file for `E1`, when the app starts, then `x.part` is deleted and `E1` shows no state.
- AC-11 (file format): Given the library names the file `../keep.mp3` for `E1` and that file exists, when the app starts and the user removes the podcast, then `keep.mp3` still exists.
- AC-12 (settings): Given `config.toml` has the lines `[download]` and `parallel = 0`, when the program runs, then stderr is `poc: <path>:2: parallel must be 1 to 10` and the exit code is 1.
- AC-13 (FR-1): When the user presses `d` twice on `E1`, then it is requested once.
- AC-14 (FR-14): Given the file of `E1` cannot be deleted because of the error `denied`, when the user deletes it in the Downloads tab, then row 24 is ` Cannot delete E1: denied` and `E1` is still listed.

## Out of Scope
- Pausing and resuming downloads, also after a restart.
- Downloading new episodes automatically.
- Playing audio.
