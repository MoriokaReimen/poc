---
type: Requirement
title: Sci-fi theme and icons
description: Add a sci-fi theme that becomes the default, and plain Unicode icons for new, downloading and downloaded items.
status: stable
generated: { by: claude-code/claude-opus-5-5, at: "2026-12-20T22:11:56Z" }
---

# Sci-fi theme and icons

## Summary
A new theme `scifi` gives POC neon colors on a dark background, double-line borders and a small banner, and it becomes the default. Icons show at a glance which items are new, downloading or downloaded. It follows the [app-wide contract](../contract.md).

## Settings

| Key | Values | Default |
|---|---|---|
| `theme` | `"scifi"`, `"dark"`, `"light"` | `"scifi"` |

Overrides `config-file` FR-3 and AC-1 for the default theme, and C-7 and C-10 in the `scifi` theme only. `dark` and `light` look as before, apart from the icons below, which apply to every theme.

## Functional Requirements

### Theme
- FR-1: In the `scifi` theme every cell of the screen has the background color RGB(10, 14, 26), and text without another color has the color RGB(200, 211, 245).
- FR-2: Panel and dialog borders use double lines (`╔ ═ ╗ ║ ╚ ╝`) in the color RGB(0, 229, 255), with the title in the same place as with rounded corners: `╔ Podcasts ═…═╗`.
- FR-3: Panel and dialog titles are bold and RGB(0, 229, 255). The tab numbers in the tab bar (`1` to `4`, and later `5`) are RGB(255, 43, 214).
- FR-4: The selected tab and the selected list item stay in reversed video (C-10).
- FR-5: The played part (`━`) of the progress bar in the player panel is RGB(255, 43, 214).
- FR-6: Row 1 ends with the banner `◢ POC ◣` in RGB(255, 43, 214), its last character at column `W`-1. It is shown only when at least two spaces stay between the last tab and the banner.
- FR-7: Error messages in the status line (C-15) are RGB(255, 85, 85) in the `scifi` theme.

### Icons
- FR-8: The marker of a new episode, and of a podcast with new episodes (`feed-update-check` FR-7), is `●` instead of `•`. Overrides C-24 and `feed-update-check` FR-7 for the character.
- FR-9: A track has the marker `♪` wherever it is listed (YouTube Music tab, my lists, Downloads tab).
- FR-10: The state in a right-hand text starts with an icon and a space: `○ queued`, `↓ <n>%` or `↓ <n> MB` while downloading, `✗ failed`, `✓ downloaded`, `✓ played`. In the Downloads tab, a downloaded file shows `✓ <n> MB`. An item without a state shows no icon.

## Screen text
The icons and the banner are the same in every language.

## Acceptance Criteria
The terminal is 80x24 and the app uses an in-memory screen, unless stated.

- AC-1 (FR-1, FR-2, FR-3): Given an empty `config.toml`, when the app starts, then row 2 starts with `╔ Podcasts ═`, row 2 ends with `╗`, row 20 is `╚` followed by `═` up to `╝` at column 80, row 21 starts with `╔ Player ═`, every cell of rows 1 to 24 has the background RGB(10, 14, 26), and the title `Podcasts` is bold and RGB(0, 229, 255).
- AC-2 (FR-6): In AC-1, row 1 has `◢ POC ◣` at columns 73 to 79 in RGB(255, 43, 214), and the `1` of `1 Podcasts` is RGB(255, 43, 214).
- AC-3 (FR-6): Given `language = "ja"`, when the app starts, then the tab bar ends at column 67 and row 1 has `◢ POC ◣` at columns 73 to 79.
- AC-4 (FR-2): Given `theme = "scifi"`, when the user presses `?`, then the help dialog has double-line borders and the title `Help` in RGB(0, 229, 255).
- AC-5 (FR-4): Given two podcasts, the selected row is in reversed video in the `scifi` theme.
- AC-6 (FR-1): Given `theme = "dark"`, the screen equals `specs/app-shell/main-80x24.txt` apart from changes of later features, and no cell has a background color; the same holds for `theme = "light"`.
- AC-7 (FR-7): Given a failed download of `E1`, row 24 ` Cannot download E1: HTTP 404` is RGB(255, 85, 85) in the `scifi` theme.
- AC-8 (FR-8): After `feed-update-check` AC-1, row 3 has `●` at column 3 and `Alpha` from column 5.
- AC-9 (FR-9, FR-10): Given the track `T1` downloaded with 3,000,000 bytes, the YouTube Music tab row 3 has `♪` at column 3 and ends with `✓ downloaded` at column 78; in the Downloads tab its row ends with `✓ 3 MB`.
- AC-10 (FR-10): Given `E1` queued, `E2` at 45 %, `E3` failed and `E4` downloaded, the episode rows end with `○ queued  2026-12-05`, `↓ 45%  2026-12-05`, `✗ failed  2026-12-05` and `✓ downloaded  2026-12-05`.
- AC-11 (settings): Given `config.toml` has the lines `# colors` and `theme = "blue"`, when the program runs, then stderr is `` poc: <path>:2: unknown variant `blue`, expected one of `scifi`, `dark`, `light` `` and the exit code is 1. Overrides `config-file` AC-5.

## Effect on existing tests
- The acceptance criteria of earlier features describe the `dark` theme. Their tests that compare exact screen text or colors use `theme = "dark"`; the shared test helper may set it. What they assert stays the same, apart from the icons of FR-8 to FR-10, which they update.
- `config-file` AC-1 now expects the `scifi` colors.

## Out of Scope
- Custom colors, animations and blinking text.
- Icons that need a special font (Nerd Font) or emoji.
- Changing the layout of rows and columns.
