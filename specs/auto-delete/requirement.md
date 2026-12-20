---
type: Requirement
title: Auto-delete
description: Delete played files after some days and keep the downloads under a size limit.
status: stable
generated: { by: claude-code/claude-opus-5-5, at: "2026-12-20T11:33:22Z" }
---

# Auto-delete

## Summary
POC removes files that the user has already played, so that downloads do not fill the disk. It follows the [app-wide contract](../contract.md). "Item" means an episode or a track.

## Settings

| Key | Values | Default |
|---|---|---|
| `[auto_delete]` `enabled` | `true`, `false` | `true` |
| `[auto_delete]` `played_after_days` | whole number from 0 to 3650; 0 turns this rule off | `7` |
| `[auto_delete]` `max_total_mb` | whole number from 0 to 10000000; 0 turns this rule off | `5000` |

## Functional Requirements
- FR-1: When `enabled` is `true`, auto-delete runs at startup and after each finished download.
- FR-2: Age rule: the file of an item that was played to the end at least `played_after_days` times 24 hours ago is deleted.
- FR-3: Size rule: while the files of all items together are larger than `max_total_mb` (1 MB is 1,000,000 bytes), the file of the item that was played longest ago is deleted. It runs after the age rule.
- FR-4: These files are never deleted: files of items that were never played to the end, files that were downloaded (`downloaded_at`) after their item was last played to the end, files of items in a my list, the file that is loaded in the player, and files that are not in the library.
- FR-5: A deleted file is treated as in `episode-download` FR-12: the item stays and can be downloaded again. Its played time stays.
- FR-6: When files were deleted, `Deleted played files: <n>` is shown.
- FR-7: When the files are still larger than the limit after the size rule, `Downloads use <n> MB, limit <m> MB` is shown instead, with `<n>` rounded up. This is not an error message.
- FR-8: A file that cannot be deleted shows `Cannot delete <title>: <reason>`, and the run goes on with the next one.
- FR-9: A played time in the future, for example after a clock change, never causes a deletion by the age rule.

## Screen text

| English | Japanese | Simplified Chinese |
|---|---|---|
| `Deleted played files: <n>` | `再生済みのファイルを削除しました: <n>` | `已删除播放过的文件: <n>` |
| `Downloads use <n> MB, limit <m> MB` | `ダウンロードの合計 <n> MB (上限 <m> MB)` | `下载占用 <n> MB，上限 <m> MB` |

## Acceptance Criteria
The clock is a fake at 2026-12-20T10:00:00Z. The media files are small; their sizes come from the library. The terminal is 80x24 and the settings are the defaults, unless stated.

- AC-1 (FR-2, FR-6): Given `E1` was played at 2026-12-13T10:00:00Z and `E2` at 2026-12-13T10:00:01Z, both downloaded, when the app starts, then only the file of `E1` is deleted, row 24 is ` Deleted played files: 1`, and `E1` is still in its podcast without a state.
- AC-2 (FR-3): Given `max_total_mb = 10` and `E1`, `E2` and `E3` with 5,000,000 bytes each, played 1, 3 and 2 days ago, when the app starts, then only the file of `E2` is deleted.
- AC-3 (FR-3): Given the same files and `max_total_mb = 15`, then nothing is deleted, because the total is not larger than the limit.
- AC-4 (FR-4, FR-7): Given `max_total_mb = 10` and three files with 5,000,001 bytes each that were never played, when the app starts, then nothing is deleted and row 24 is ` Downloads use 16 MB, limit 10 MB`.
- AC-5 (FR-4): Given `E1` and the track `T1` were played 30 days ago and are in a my list, when the app starts, then both files still exist.
- AC-6 (FR-1, FR-4): Given `E1` was played 30 days ago and is playing again now, when another download finishes, then the file of `E1` still exists.
- AC-7 (FR-1): Given `max_total_mb = 10`, `E1` with 6,000,000 bytes played yesterday and `E2` not downloaded, when the download of `E2` with 5,000,000 bytes finishes, then the file of `E1` is deleted and row 24 is ` Deleted played files: 1`.
- AC-8 (settings): Given `enabled = false`, or both other settings are 0, and `E1` was played 400 days ago, then its file is not deleted.
- AC-9 (FR-4): Given the media directory holds `other.mp3`, which is not in the library, when the app starts, then that file still exists.
- AC-10 (FR-8): Given `E1` and `E2` were played 30 days ago and the file of `E1` cannot be deleted because of the error `denied`, when the app starts, then row 24 is ` Cannot delete E1: denied`, `E1` is still `played` and the file of `E2` is deleted.
- AC-11 (FR-9): Given `E1` was played at 2027-01-01T00:00:00Z, then its file is not deleted.
- AC-12 (settings): Given `config.toml` has the lines `[auto_delete]` and `played_after_days = -1`, when the program runs, then stderr is `poc: <path>:2: played_after_days must be 0 to 3650` and the exit code is 1.
- AC-13 (FR-4): Given `E1` was played 30 days ago and its file was deleted, when the user downloads `E1` again and that download finishes, then its file still exists, also after a restart and with `max_total_mb = 1`.

## Out of Scope
- Deleting files that were never played.
- Asking before a deletion, and a trash folder.
- Different rules for each podcast.
