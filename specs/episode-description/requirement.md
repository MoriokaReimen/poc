---
type: Requirement
title: Episode description
description: Read the description of an episode in a dialog, loaded from its feed.
status: stable
generated: { by: claude-code/claude-opus-5-6, at: "2026-12-22T07:51:18Z" }
---

# Episode description

## Summary
`i` shows what an episode is about, so that the user can decide whether to play or download it. POC loads the text from the feed when it is asked for, because `library.json` is written as a whole at every save and would become large with all descriptions. It follows the [app-wide contract](../contract.md).

## Functional Requirements

### Opening and closing
- FR-1: `i` on an episode, in an episode list, an open my list or the Downloads tab, opens the dialog and loads the feed of its podcast in the background.
- FR-2: `i` does nothing on a track, without a selected item and in every other view.
- FR-3: The dialog has the title of the episode as its title, cut as in C-12, is 76 columns wide and 18 rows high and is centered. Its first 15 rows hold the text, the last row the keys.
- FR-4: The first row of the text is `Loading...` until the feed is there, and `No description` when the episode is no longer in the feed or its description is empty, also when the feed has no audio episodes any more.
- FR-5: `Esc` and `i` close the dialog.
- FR-6: A result only goes to an open dialog that is loading and that is for the same episode. Otherwise a description is ignored.
- FR-7: When the feed cannot be loaded, the dialog of this episode closes if it is still loading, and `Cannot load <url>: <reason>` is shown and logged with the reasons of `feed-subscription` FR-7, except `no audio episodes` (FR-4). The limits of `feed-subscription` FR-8 apply.
- FR-8: The library is not changed: showing a description adds no episode, removes no `●` mark and saves nothing.

### Which text
- FR-9: The episode is the first entry of the feed with its ID, which is made as in `feed-subscription` FR-6.
- FR-10: The description is that of `content:encoded` in RSS, or of `description` when the first is missing or has no text. In Atom it is that of `content`, or else of `summary`. "No text" means that nothing is left after FR-11 to FR-16.

### From HTML to text
- FR-11: HTML tags and comments are left out, and also the content of `script` and `style`. A `<` that no letter, `/` or `!` follows is text.
- FR-12: `br` starts a new row. The start and the end of `div`, `li` and `tr` start a new row if the current one is not empty. The start and the end of `p`, `h1` to `h6`, `ul`, `ol` and `blockquote` put one empty row between the text before and after them.
- FR-13: An `li` starts with `• `. The text of a block that begins directly after it stays on this row. An `li` without text is left out.
- FR-14: In a description with one of the tags of FR-12, line breaks in the source are spaces. In any other description they start a new row.
- FR-15: HTML character references such as `&amp;`, `&eacute;` and `&#8217;` become their characters, each one once. An unknown one stays as it is.
- FR-16: A no-break space (`&nbsp;`) counts as a space. Several spaces in a row become one, and spaces at the start and the end of a row are left out. Several empty rows in a row become one, and those at the start and the end are left out.
- FR-17: C-26 applies to each row. Overrides C-26 for line breaks, which FR-12 and FR-14 handle.

### Reading
- FR-18: Text that is wider than the 72 columns of the dialog continues on the next row (C-12). A row is broken at a space, which is then left out, or before or after a full-width character. A word that is wider than a row starts on a new row and is broken at the end of each row.
- FR-19: `j` or `Down` and `k` or `Up` scroll by one row, `PageDown` and `PageUp` by 15 rows, and `Home` and `End` go to the start and the end. Scrolling stops at the first row, and when the last row of the text is the last visible one. A text of at most 15 rows does not scroll.

### Help
- FR-20: The help dialog has the row `i`, `Episode description` after `/` and is 23 rows high. Overrides `feed-subscription` FR-19 and `list-search` FR-14 for the rows and the size. The key hints in the status line are unchanged.

## Screen text

| English | Japanese | Simplified Chinese |
|---|---|---|
| `Loading...` | `読み込み中...` | `正在加载...` |
| `No description` | `説明はありません` | `没有简介` |
| `j/k: Scroll  Esc: Close` | `j/k: スクロール  Esc: 閉じる` | `j/k: 滚动  Esc: 关闭` |
| `Episode description` | `エピソードの説明` | `单集简介` |

## Acceptance Criteria
The terminal is 80x24, the theme is `dark` and the app uses an in-memory screen, unless stated. The dialog covers columns 3 to 78 and rows 4 to 21: the text is in rows 5 to 19 from column 5, and the keys are in row 20. The podcast `Alpha` has the URL `https://a.example/rss` and the episodes `E1` and `E2`.

- AC-1 (FR-1, FR-3, FR-4): Given the episode list of `Alpha` with `E1` selected, when the user presses `i`, then the dialog `E1` is open, row 5 shows `Loading...`, row 20 shows `j/k: Scroll  Esc: Close` and the only action is to load the description of `E1` from `https://a.example/rss`.
- AC-2 (FR-4): Given AC-1, when the description `About E1` arrives, then row 5 shows `About E1`. When there is none, row 5 shows `No description`.
- AC-3 (FR-1, FR-2): `i` works the same on an episode in an open my list and in the Downloads tab, also when its podcast is no longer subscribed. It does nothing on a track there, in the podcast list, the my lists, the YouTube Music tab, the About tab and in empty views.
- AC-4 (FR-5, FR-6): Given AC-1, after `Esc` or `i` the dialog is closed, and the description that then arrives changes nothing. Given the dialog of `E2` was opened meanwhile, the description of `E1` is ignored and that of `E2` is shown.
- AC-5 (FR-7): Given AC-1, when the load fails with the status 404, then the dialog is closed, row 24 is ` Cannot load https://a.example/rss: HTTP 404` and the message is logged. When the dialog was closed before, the message is shown as well; an open dialog of `E2` stays.
- AC-6 (FR-8): Given `E1` is new, after AC-2 and `Esc` it still has its mark, and the library was not saved.
- AC-7 (FR-9, FR-10): In an RSS feed, `content:encoded` is used before `description`, and `description` when `content:encoded` is missing or `<p> </p>`. In an Atom feed, `content` (also of the type `xhtml`) is used before `summary`. An unknown ID and an entry without a description give none. Of two entries with the same ID, the first one counts.
- AC-8 (FR-11, FR-12, FR-15): `<p>A &amp; <b>B</b></p><!-- x --><script>y</script><p>C<br>D&eacute;</p>` as the content of a CDATA section gives the rows `A & B`, an empty one, `C` and `Dé`. `1 < 2 &nope;` stays `1 < 2 &nope;`. `&amp;lt;` gives `&lt;`, because each reference is replaced once.
- AC-9 (FR-12, FR-13): `Links:<ul><li><p>One</p></li><li>Two</li></ul>End` gives `Links:`, an empty row, `• One`, `• Two` with one empty row between them because of the `p`, an empty row and `End`.
- AC-10 (FR-14, FR-16): `One\r\nTwo\n\n\n\nThree  <b>x</b>\n` gives `One`, `Two`, an empty row and `Three x`. `<p>One\nTwo</p>` gives `One Two`.
- AC-11 (FR-17): A tab and an escape character in a description are shown as spaces.
- AC-12 (FR-18): 20 times `abcd ` gives a row with 14 of them and one with 6. 40 times `あ` gives a row of 36 and one of 4. A word of 100 letters gives a row of 72 and one of 28.
- AC-13 (FR-19): Given a text of 40 rows `1` to `40`, rows 5 to 19 show `1` to `15`; after `j` `2` to `16`, after `PageDown` `17` to `31`, after `End` `26` to `40`, after `j` the same, after `k` `25` to `39` and after `Home` `1` to `15`. A text of 15 rows does not move.
- AC-14 (FR-20): When the user presses `?`, then the screen equals `specs/episode-description/help-80x24.txt`.
- AC-15 (FR-4): With `language = "ja"` row 5 shows `読み込み中...`, then `説明はありません` without a description, and row 20 `j/k: スクロール  Esc: 閉じる`.
- AC-16 (FR-1, FR-10): Given a local HTTP server with an RSS feed, when the worker gets the action of AC-1, then the event with the description arrives; for the status 404 it holds this error.

## Effect on other specs and tests
- Overrides `feed-subscription`, Out of Scope, "Showing episode descriptions".
- `specs/episode-description/help-80x24.txt` replaces the help fixture of `list-search`. The dialog now starts in row 1. Tests that compare the help dialog or its position expect the new row and size.
- `contract.md` C-1 gets the key `i`.
- `mcp-server` FR-23: the dialog stays open when a tool changes something.

## Out of Scope
- Descriptions of tracks and of podcasts, and `itunes:summary`.
- Keeping descriptions for use without a network.
- Showing or opening the addresses of links, bold and other styles, and pictures.
- Mouse support in the dialog, and a hint for `i` in the status line.
