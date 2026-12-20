---
type: Requirement
title: My list
description: Create, edit and play own lists of episodes and tracks.
status: stable
generated: { by: claude-code/claude-opus-5-5, at: "2026-12-20T11:33:22Z" }
---

# My list

## Summary
The My Lists tab holds lists that the user makes from any episodes. A list plays from the chosen item to its end. It follows the [app-wide contract](../contract.md). "Item" means an episode; `youtube-music-download` adds tracks.

## Functional Requirements

### Lists
- FR-1: The tab shows one row per list, in the order they were created: its name, and the number of items as right-hand text.
- FR-2: `a` in the list overview opens an input dialog with the title `New list`. `Enter` creates an empty list with that name and selects it. Spaces around the name are removed.
- FR-3: `e` on a list opens an input dialog with the title `Rename list` that holds the current name. `Enter` renames the list.
- FR-4: An empty name does nothing. A name that another list already has shows `List already exists: <name>` and keeps the dialog open.
- FR-5: `x` on a list asks `Remove "<name>"?` in a dialog with the title `Remove list`. Confirming removes the list, but no files except those of FR-18, and shows `Removed: <name>`.

### Items
- FR-6: `p` on an episode, in an episode list, in an open my list or in the Downloads tab, opens a dialog with the title `Add to list` that shows the lists. `Enter` adds the episode at the end of the selected list and shows `Added to <name>`. `Esc` closes the dialog.
- FR-7: Without any list, `p` shows `No lists yet` in the status line. This is not an error message.
- FR-8: A list holds an item only once. Adding it again shows `Already in <name>` and closes the dialog.
- FR-9: `Enter` on a list shows its items with the list name as panel title: the title of each item, with its state as right-hand text (`episode-download` FR-9, without the date). An empty list shows `This list is empty`. `Esc` goes back.
- FR-10: `J` and `K` move the selected item one place down or up. The selection stays on it. At the end or start of the list they do nothing.
- FR-11: `x` on an item asks `Remove "<title>"?` in a dialog with the title `Remove from list`. Confirming removes it from this list only, without deleting a file.
- FR-12: `d` on an item downloads it, as in an episode list.

### Playing
- FR-13: `Enter` on an item plays it as in `audio-playback` FR-1 and FR-2, and the list becomes the playing list.
- FR-14: When an item of the playing list ends, the next item in the current order plays; it is downloaded first if needed. After the last item, or when the ended item is no longer in the list, the player is empty.
- FR-15: When an item of the playing list cannot be downloaded or played, its error is shown and the next item follows. If another item is still playing then, it goes on, and the playing list continues after it as in FR-14. When the reason is `no audio device` or `the audio device has stopped`, the playing list ends instead, because every other item would fail too.
- FR-16: Playing something outside the list, or removing the playing list, ends the playing list. The current item goes on.

### Keeping files
- FR-17: Removing a podcast keeps those of its episodes that are in a list, with their files. They stay in their lists and can be played and downloaded. The `<n>` of `episode-download` FR-13 counts only the files that will be deleted.
- FR-18: When such an episode leaves its last list, also because the list is removed, its file is deleted too.
- FR-20: Subscribing again to the feed of such an episode connects it with its podcast: it is listed once and keeps its file, position, played time and lists.
- FR-19: Deleting a file in the Downloads tab (`episode-download` FR-12) also works for an item in a list. The item stays in the list as not downloaded.

## File format
`library.json` has `"lists": [{"name": "...", "items": [...]}]`. How an item refers to an episode, and how episodes of removed podcasts are kept, is up to the implementation; AC-12 must hold after a restart.

## Screen text

| English | Japanese | Simplified Chinese |
|---|---|---|
| `New list` | `新しいリスト` | `新建列表` |
| `Rename list` | `リスト名を変更` | `重命名列表` |
| `Remove list` | `リストを削除` | `删除列表` |
| `Add to list` | `リストに追加` | `加入列表` |
| `Remove from list` | `リストから削除` | `从列表移除` |
| `List already exists: <name>` | `同じ名前のリストがあります: <name>` | `列表已存在: <name>` |
| `Added to <name>` | `追加しました: <name>` | `已加入: <name>` |
| `Already in <name>` | `すでに入っています: <name>` | `已在列表中: <name>` |
| `This list is empty` | `このリストは空です` | `此列表为空` |
| `Enter: Add  Esc: Cancel` | `Enter: 追加  Esc: キャンセル` | `Enter: 添加  Esc: 取消` |

The `Add to list` dialog is 60 columns wide and 12 rows high, and centered. Its first nine rows show lists as rows of C-24 with column numbers counted inside the dialog, and its last row shows the keys.

## Acceptance Criteria
The library holds the podcast `Alpha` with `E1` and `E2` downloaded and `E3` not downloaded, and no list, unless stated. "List M" is a list `Morning` with `E1`, `E2` and `E3`. The terminal is 80x24. Audio and downloads are fakes.

- AC-1 (FR-1, FR-2): Given the My Lists tab is open, when the user presses `a`, types ` Morning ` and presses `Enter`, then row 3 has `Morning` from column 5 and `0` at column 78, and is selected.
- AC-2 (FR-4): Given the list `Morning`, when the user creates another `Morning`, then row 24 is ` List already exists: Morning` and the dialog stays open. With an empty input `Enter` does nothing.
- AC-3 (FR-3): Given the list `Morning`, when the user presses `e`, then the input is `Morning`. After three times `Backspace`, `X` and `Enter`, row 3 has `MornX`.
- AC-4 (FR-5): Given list M, when the user presses `x` and `y`, then row 24 is ` Removed: Morning`, row 3 has `No lists yet`, and the files of `E1` and `E2` still exist.
- AC-5 (FR-6, FR-8): Given the list `Morning` is empty, when the user presses `p` on `E1` and `Enter`, then row 24 is ` Added to Morning` and the list has 1 item. Doing it again shows ` Already in Morning` and the list still has 1 item.
- AC-6 (FR-7): Given no list, when the user presses `p` on `E1`, then row 24 is ` No lists yet` and no dialog is open.
- AC-7 (FR-9): Given list M, when the user opens it, then the panel title is `Morning`, rows 3 and 4 are `E1` and `E2` with `downloaded` ending at column 78, and row 5 is `E3` without a state. An empty list shows `This list is empty` on row 3 from column 3.
- AC-8 (FR-10): Given list M is open with `E1` selected, when the user presses `J`, then the order is `E2`, `E1`, `E3` and row 4 is selected. `K` twice gives the first order with row 3 selected.
- AC-9 (FR-11): Given list M is open, when the user presses `x` and `y`, then the list is `E2`, `E3` and the file of `E1` still exists.
- AC-10 (FR-13, FR-14): Given list M, when the user plays `E1` from the list and it ends, then `E2` plays. When `E2` ends, `E3` is downloaded and then plays. When `E3` ends, the player is empty.
- AC-11 (FR-15, FR-16): Given list M plays `E2`, when it ends and the download of `E3` fails with status 404, then row 24 is ` Cannot download E3: HTTP 404` and the player is empty. Given list M plays `E1` and the user then plays `E2` from the episode list, when `E2` ends, then the player is empty.
- AC-12 (FR-17, FR-18): Given a list with only `E1`, when the user removes the podcast `Alpha`, then the question is `Remove "Alpha" and its 1 files?`; after `y`, and after a restart, the file of `E1` exists, the file of `E2` does not, and `E1` can be played from the list. When `E1` is removed from the list, its file is deleted.
- AC-13 (FR-14): Given list M plays `E1` and the user moves `E3` to the second place, when `E1` ends, then `E3` is next.
- AC-14 (FR-19): Given list M, when the user deletes the file of `E1` in the Downloads tab, then `E1` is still in the list, without a state.

## Out of Scope
- Shuffle and repeat.
- Automatic lists, and importing or exporting lists.
- Adding a whole podcast at once.
