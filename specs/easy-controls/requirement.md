---
type: Requirement
title: Easy controls
description: Show the keys of the current view, explain empty tabs, add page keys and mouse support.
status: stable
generated: { by: claude-code/claude-opus-5-5, at: "2026-12-20T22:11:56Z" }
---

# Easy controls

## Summary
POC becomes easier to learn: the status line shows the keys that work where the user is, empty tabs say what to do first, page keys move faster through long lists, and the mouse can select, open, scroll and seek. It follows the [app-wide contract](../contract.md).

## Functional Requirements

### Key hints
- FR-1: The status line shows ` ? Help  q Quit` followed by the hints of the current view, two spaces between hints. A hint is the key and its description from the help dialog, for example `a Add`. Overrides C-14 and `app-shell` for the text of the key hints.
- FR-2: The hints of each view, in this order:

| View | Hints |
|---|---|
| Podcasts tab, no podcasts | `a` |
| Podcasts tab | `Enter`, `a`, `x`, `r` |
| Episode list | `Enter`, `d`, `p`, `Esc` |
| My Lists tab, no lists | `a` |
| My Lists tab | `Enter`, `a`, `e`, `x` |
| Open my list | `Enter`, `J/K`, `x`, `Esc` |
| YouTube Music tab, no tracks | `a` |
| YouTube Music tab | `Enter`, `d`, `p`, `a`, `x` |
| Downloads tab, no downloads | none |
| Downloads tab | `Enter`, `x` |

- FR-3: Hints that do not fit before column `W` are left out from the end, whole hints only.
- FR-4: While a dialog is open, the status line shows the hints of the view behind it. A message replaces the hints as before (C-14).

### Empty views
- FR-5: An empty view shows a second line on row 5 from column 3, below its text on row 3:

| View | Row 5 |
|---|---|
| Podcasts tab | `Press a to add a podcast feed URL.` |
| My Lists tab | `Press a to create a list.` |
| YouTube Music tab | `Press a to add a YouTube Music URL.` |
| Downloads tab | `Press d on an episode or track to download it.` |
| Open my list | `Press p on an episode or track to add it.` |

### Page keys
- FR-6: `PageDown` and `PageUp` move the selection by the number of list rows that are visible, and stop at the last and first item (C-5). They work in every list, also in the `Add to list` dialog.
- FR-7: `Home` and `End` select the first and the last item of the list.
- FR-8: `Shift+Tab` selects the previous tab, and goes from the first tab to the last one.

### Mouse
- FR-9: POC turns on mouse reporting when it starts and turns it off before every exit, together with the other terminal settings (C-23).
- FR-10: A left click on a tab name in row 1 selects that tab.
- FR-11: A left click on a list row selects that item. A left click on the item that is already selected acts like `Enter`.
- FR-12: Scrolling the mouse wheel down or up moves the selection of the current list by one item per step.
- FR-13: A left click on a cell of the 20-cell progress bar in the player panel seeks to `<cell index> / 20` of the length, counted from 0 at the left and rounded down to whole seconds. With an unknown length it does nothing.
- FR-14: While a dialog is open, mouse events do nothing (C-2). Clicks elsewhere, other buttons and dragging do nothing.

## Screen text
The hint descriptions are those of the help dialog in each language.

| English | Japanese | Simplified Chinese |
|---|---|---|
| `Press a to add a podcast feed URL.` | `a キーでポッドキャストのフィードURLを追加します。` | `按 a 添加播客订阅地址。` |
| `Press a to create a list.` | `a キーでリストを作成します。` | `按 a 创建列表。` |
| `Press a to add a YouTube Music URL.` | `a キーで YouTube Music の URL を追加します。` | `按 a 添加 YouTube Music 链接。` |
| `Press d on an episode or track to download it.` | `エピソードや曲で d キーを押すとダウンロードします。` | `在单集或曲目上按 d 下载。` |
| `Press p on an episode or track to add it.` | `エピソードや曲で p キーを押すと追加します。` | `在单集或曲目上按 p 加入。` |

## Acceptance Criteria
The terminal is 80x24, the theme is `dark` and the app uses an in-memory screen, unless stated.

- AC-1 (FR-1, FR-2, FR-5): When the app starts, then the screen equals `specs/easy-controls/main-80x24.txt`: row 5 is `│ Press a to add a podcast feed URL.` padded to `│` at column 80, and row 24 is ` ? Help  q Quit  a Add`.
- AC-2 (FR-4): When the user presses `?`, then the screen equals `specs/easy-controls/help-80x24.txt`.
- AC-3 (FR-2): Given two podcasts, row 24 is ` ? Help  q Quit  Enter Open or play  a Add  x Remove  r Check for updates`.
- AC-4 (FR-2, FR-3): Given the episode list of `Alpha` is open, row 24 is ` ? Help  q Quit  Enter Open or play  d Download  p Add to a list`, because `Esc Close or go back` does not fit.
- AC-5 (FR-2): Given an open my list with one item, row 24 is ` ? Help  q Quit  Enter Open or play  J/K Move item down/up  x Remove`; given the Downloads tab with one download, row 24 is ` ? Help  q Quit  Enter Open or play  x Remove`.
- AC-6 (FR-2): Given `language = "ja"` and no podcasts, row 24 is ` ? ヘルプ  q 終了  a 追加`.
- AC-7 (FR-4): Given two podcasts and the remove dialog is open, row 24 is the same as in AC-3. After `Downloaded: E1`, row 24 is ` Downloaded: E1`.
- AC-8 (FR-5): Given no lists, tracks or downloads, the tabs 2, 3 and 4 show on row 5 `Press a to create a list.`, `Press a to add a YouTube Music URL.` and `Press d on an episode or track to download it.`; an empty open my list shows `This list is empty` on row 3 and `Press p on an episode or track to add it.` on row 5.
- AC-9 (FR-6): Given a podcast with 40 episodes and its list open with `E1` selected and `n` episode rows visible, when the user presses `PageDown`, then `E<1+n>` is selected; after `PageDown` twice more `E40` is selected; after `PageUp` `E<40-n>` is selected.
- AC-10 (FR-7): In AC-9, `End` selects `E40` and `Home` selects `E1`.
- AC-11 (FR-8): Given the Podcasts tab, when the user presses `Shift+Tab`, then the last tab is selected; `Shift+Tab` again selects the tab before it.
- AC-12 (FR-10): When the user clicks on `Downloads` in row 1, then the Downloads tab is selected.
- AC-13 (FR-11): Given two podcasts with `Alpha` selected, when the user clicks on row 4, then `Beta` is selected; a second click on row 4 opens the episode list of `Beta`.
- AC-14 (FR-12): Given a podcast list with 3 podcasts and the first selected, when the wheel scrolls down twice, then the third is selected; scrolling down once more keeps it.
- AC-15 (FR-13): Given `E1` with the length 45:00 plays, when the user clicks on the sixth cell of the bar (index 5), then the position is 11:15.
- AC-16 (FR-14): Given the help dialog is open, when the user clicks on `Downloads` in row 1, then nothing changes.
- AC-17 (FR-9): When the built program runs in a pseudo-terminal and the user presses `q`, then POC wrote `ESC [?1000h` with SGR mouse mode (`ESC [?1006h`) after starting and the matching `l` sequences before it ended, and the exit code is 0.

## Effect on existing tests
- `specs/easy-controls/main-80x24.txt` and `specs/easy-controls/help-80x24.txt` replace the fixtures of `volume-control`.
- Tests that compare row 24 or row 5 with the old text now expect the hints and the second line.

## Out of Scope
- Mouse support in dialogs, dragging the progress bar, and right-click menus.
- Changing the key bindings.
- Hints for the player keys.
