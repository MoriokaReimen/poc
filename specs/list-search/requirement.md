---
type: Requirement
title: List search
description: Find an item of the current list by typing a part of its title.
status: stable
generated: { by: claude-code/claude-opus-5-6, at: "2026-12-22T07:18:46Z" }
---

# List search

## Summary
`/` opens a dialog that narrows the current list down while the user types, so that an item in a long list is found without scrolling. `Enter` selects the found item in the list behind. It follows the [app-wide contract](../contract.md).

## Functional Requirements

### Opening
- FR-1: `/` opens the dialog for the list that the content panel shows: the podcasts, the open episode list, the my lists, the open my list, the tracks or the downloads.
- FR-2: `/` does nothing in the About tab and when the list is empty.

### Dialog
- FR-3: The dialog has the title `Search`, is 76 columns wide and 18 rows high and is centered. Its first row holds `/` and the input, the next 14 rows the matches, and the last row the keys. Overrides C-25 for the size and the rows of this dialog. When the input is too wide, `/` stays and the end of the input follows it.
- FR-4: The matches are the items whose title holds every word of the input, in the order of the list. Words are separated by spaces. An empty input matches every item.
- FR-5: The comparison ignores upper and lower case and the difference between full-width and half-width characters (Unicode NFKC).
- FR-6: Each match is a list row as in C-24 with its title only, without a marker and right-hand text, from column 5 to 76 of an 80 columns wide screen. The reversed video of the selected match covers these columns.
- FR-7: Without a match, the first row of the matches shows `No matches`.

### Keys
- FR-8: Every printable key, also `j`, `k`, `q` and `?`, adds to the input; `Backspace` deletes its last character. Every change of the input selects the first match.
- FR-9: `Down`, `Up`, `PageDown`, `PageUp` (14 rows), `Home` and `End` move the selection of the matches as in C-5.
- FR-10: `Enter` closes the dialog and selects the match in the list behind. It does not open or play it. Without a match it does nothing.
- FR-11: `Esc` closes the dialog and leaves the selection of the list as it was.
- FR-12: Text can be pasted into the input as in the input dialogs (`url-paste` FR-2 and FR-4).
- FR-13: When background work changes the list while the dialog is open, the matches follow it. The selection stays on its row, or on the last match when there are fewer.

### Help
- FR-14: The help dialog has the row `/`, `Search` after `r` and is 22 rows high. Overrides `feed-subscription` FR-19 for the rows and the size. The key hints in the status line are unchanged.

## Screen text

| English | Japanese | Simplified Chinese |
|---|---|---|
| `Search` | `検索` | `搜索` |
| `No matches` | `一致する項目がありません` | `没有匹配项` |
| `Enter: Select  Up/Down: Move  Esc: Cancel` | `Enter: 選択  Up/Down: 移動  Esc: キャンセル` | `Enter: 选择  Up/Down: 移动  Esc: 取消` |

## Acceptance Criteria
The terminal is 80x24, the theme is `dark` and the app uses an in-memory screen, unless stated. The dialog covers columns 3 to 78 and rows 4 to 21: the input is in row 5 from column 5, the matches are in rows 6 to 19 with their titles from column 7, and the keys are in row 20.

- AC-1 (FR-1, FR-3, FR-4, FR-6): Given the podcasts `Alpha`, `Beta` and `Gamma`, when the user presses `/`, then the dialog `Search` is open, row 5 shows `/`, rows 6 to 8 show the three titles, row 6 is in reversed video from column 5 to 76 and row 20 shows `Enter: Select  Up/Down: Move  Esc: Cancel`.
- AC-2 (FR-4, FR-10): Given AC-1, when the user types `ga`, then row 5 shows `/ga`, row 6 `Gamma` and row 7 nothing; after `Enter` the dialog is closed, `Gamma` is selected in the podcast list and its episodes are not open.
- AC-3 (FR-1, FR-10): Given an open episode list with `E1` to `E40`, when the user presses `/`, types `e37` and presses `Enter`, then `E37` is selected and visible; `Enter` again acts on `E37`.
- AC-4 (FR-1, FR-10): The same works in the my lists, an open my list, the tracks and the downloads: the found item is selected in the list behind.
- AC-5 (FR-2): `/` changes nothing in the About tab, in each empty tab and in an empty open my list.
- AC-6 (FR-4): Given the episodes `Rust and audio`, `Audio news` and `Rust news`, the input `news rust` matches only `Rust news`; an input of spaces matches all three.
- AC-7 (FR-5): The input `ABC` matches `ａｂｃ radio`, and `ﾗｼﾞｵ` matches `ラジオ`.
- AC-8 (FR-7, FR-10): Given AC-1, after `zz` row 6 shows `No matches` from column 5, and `Enter` leaves the dialog open.
- AC-9 (FR-8): Given AC-1, typing `jkq?/` gives `/jkq?/` in row 5 and starts no action; `Backspace` then gives `/jkq?`.
- AC-10 (FR-8, FR-9): Given 40 matches, `Down` selects the second, `PageDown` the 16th, `End` the last and `Home` the first one, always visible; `Up` on the first keeps it. After `Down`, typing a character selects the first match.
- AC-11 (FR-11): Given `Beta` is selected, after `/`, `a`, `Down` and `Esc` the dialog is closed and `Beta` is still selected.
- AC-12 (FR-12): Given the dialog is open, a paste of `ga\n` gives `/ga ` and shows only `Gamma`; `Ctrl+V` asks to read the clipboard, and its text is added.
- AC-13 (FR-13): Given the dialog is open over an episode list with one episode, when a check for updates adds a newer one, then both are matches. Given the last of two matches in the Downloads tab is selected, when auto-delete takes one of the two out of the list, then the other one is the only match and is selected, and `Enter` selects it.
- AC-14 (FR-14): When the user presses `?`, then the screen equals `specs/list-search/help-80x24.txt`.
- AC-15 (FR-3): With `language = "ja"` the title is `検索`, the keys are `Enter: 選択  Up/Down: 移動  Esc: キャンセル`, and no match shows `一致する項目がありません`.

## Effect on other specs and tests
- `specs/list-search/help-80x24.txt` replaces the help fixture of `about-tab`. Tests that compare the help dialog or its position expect the new row and size.
- `contract.md` C-1 gets the key `/`.

## Out of Scope
- Searching in all lists at once, in descriptions, or on the internet.
- Keeping the list itself filtered after the dialog is closed.
- Mouse support in the dialog, and a hint for `/` in the status line.
