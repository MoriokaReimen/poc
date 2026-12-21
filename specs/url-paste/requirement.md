---
type: Requirement
title: URL paste
description: Paste text into input dialogs from the terminal, the clipboard or the mouse selection.
status: stable
generated: { by: claude-code/claude-opus-5-5, at: "2026-12-22T09:00:00Z" }
---

# URL paste

## Summary
A URL copied in a browser can be pasted into the input dialogs of POC in the usual ways: the paste command of the terminal, `Ctrl+V`, `Shift+Insert`, or a middle click. It follows the [app-wide contract](../contract.md).

## Functional Requirements
- FR-1: While the TUI is active, POC turns on bracketed paste mode of the terminal (`ESC [ ? 2004 h`), so a paste arrives as one piece of text and not as key presses. It turns it off (`ESC [ ? 2004 l`) on every exit, before the terminal is restored (C-23).
- FR-2: Text pasted while an input dialog is open is added at the end of the input. Each line break, tab and other control character in it becomes a space (as in C-26). Pasting never submits the input: `Enter` still does (C-3).
- FR-3: Pasted text while no input dialog is open does nothing.
- FR-4: `Ctrl+V` and `Shift+Insert` in an input dialog paste the text of the system clipboard as in FR-2. A middle click anywhere while an input dialog is open pastes the primary selection (the text last selected with the mouse) as in FR-2.
- FR-5: The clipboard is read outside the UI thread (C-16). Keys keep working meanwhile; the text is added when it arrives, if an input dialog is still open; otherwise it is dropped.
- FR-6: An empty clipboard pastes nothing. A clipboard that cannot be read shows `Cannot paste: <reason>` in the status line (C-15) and leaves the input as it is.
- FR-7: The help dialog is unchanged; the input dialog key row (C-25) stays as it is.

## Screen text

| English | Japanese | Simplified Chinese |
|---|---|---|
| `Cannot paste: <reason>` | `貼り付けできません: <reason>` | `无法粘贴: <reason>` |

## Acceptance Criteria
The terminal is 80x24, the theme is `dark` and the app uses an in-memory screen, unless stated. The clipboard is a fake given by the test.

- AC-1 (FR-2): Given the `Add podcast` input is open, when the terminal pastes `https://example.com/feed.xml`, then the input shows `https://example.com/feed.xml` and no feed is loaded; after `Enter`, `LoadFeed("https://example.com/feed.xml")` is started.
- AC-2 (FR-2): Given the input holds `ab`, when `c\r\nd\te` is pasted, then the input is `abc  d e`.
- AC-3 (FR-2): Given the `Add track URL` input is open, when a URL that ends with a line break is pasted and `Enter` pressed, then the tracks of the URL without the line break are loaded.
- AC-4 (FR-3): Given no dialog is open in the Podcasts tab, when `aq` is pasted, then the screen is unchanged and the app keeps running.
- AC-5 (FR-4, FR-5): Given the `Add podcast` input is open, when the user presses `Ctrl+V`, then the app asks to read the clipboard; when the text `https://a.example/rss` arrives, the input shows it.
- AC-6 (FR-4): Given the input is open, `Shift+Insert` asks to read the clipboard; a middle click asks to read the primary selection.
- AC-7 (FR-5): Given `Ctrl+V` was pressed and the user then pressed `Esc`, when the clipboard text arrives, no dialog opens and nothing changes.
- AC-8 (FR-6): Given the clipboard cannot be read because `no display`, the status line is ` Cannot paste: no display` and the input is unchanged; an empty clipboard text changes nothing.
- AC-9 (FR-1): When POC runs in a pseudo-terminal and quits with `q`, then it wrote `ESC[?2004h` after start and `ESC[?2004l` before leaving the alternate screen.
- AC-10 (FR-4): Given no input dialog is open, `Ctrl+V` and a middle click do nothing.

## Out of Scope
- Copying text out of POC, and a key that copies a URL.
- Paste in confirmation dialogs or outside input dialogs.
- Editing in the middle of the input (cursor keys).
