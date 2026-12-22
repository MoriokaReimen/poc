---
type: Contract
title: App-wide contract
description: Keys, screen layout, messages, files and exit codes that every feature follows.
status: stable
generated: { by: claude-code/claude-opus-5-6, at: "2026-12-22T13:50:00Z" }
---

# App-wide contract

Every feature meets these rules as well as its own `requirement.md`. Rows and columns are counted from 1. `W` and `H` are the terminal width and height.

## Keys

- C-1: These keys have the same meaning everywhere. A key does nothing until the feature that owns it is implemented.

| Key | Action | Owner |
|---|---|---|
| `1`, `2`, `3`, `4` | Go to that tab | `app-shell` |
| `5` | Go to the About tab | `about-tab` |
| `Tab` | Go to the next tab; from the last tab, go to the first | `app-shell` |
| `Shift+Tab` | Go to the previous tab; from the first tab, go to the last | `easy-controls` |
| `?` | Open or close help | `app-shell` |
| `Esc` | Close the dialog, or go back one level | `app-shell` |
| `q` | Quit | `app-shell` |
| `Ctrl+C` | Quit | `app-shell` |
| `j` or `Down`, `k` or `Up` | Move the selection down, up | `feed-subscription` |
| `Enter` | Open the selected item | `feed-subscription` |
| `PageDown`, `PageUp` | Move the selection by one page | `easy-controls` |
| `Home`, `End` | Select the first, the last item | `easy-controls` |
| `a` | Add a feed, list or YouTube URL, depending on the tab | `feed-subscription`, `my-list`, `youtube-music-download` |
| `x` | Remove the selected item, after confirmation | `feed-subscription`, `my-list`, `youtube-music-download` |
| `d` | Download the selected item | `episode-download` |
| `Enter` on an episode or track | Play it; download it first if needed | `audio-playback` |
| `Space` | Pause or resume | `audio-playback` |
| `h` or `Left`, `l` or `Right` | Seek back 10 s, forward 30 s | `audio-playback` |
| `-`, `+` | Volume down, up | `audio-playback` |
| `m` | Mute or unmute | `volume-control` |
| `<`, `>` | Speed down, up (0.5x to 2.0x) | `audio-playback` |
| `p` | Add the selected item to a my list | `my-list` |
| `J`, `K` | Move an item down, up inside a my list | `my-list` |
| `e` | Rename the selected my list | `my-list` |
| `r` | Check for updates now | `feed-update-check` |
| `/` | Search in the current list | `list-search` |
| `i` | Show the description of the selected episode | `episode-description` |

- C-2: While a dialog is open, only the keys of that dialog and `Ctrl+C` work. All other keys do nothing.
- C-3: In a text input, every printable key is text, including `q` and `?`. `Enter` submits and `Esc` cancels.
- C-4: In a confirmation dialog, `y` confirms; `n` and `Esc` cancel.
- C-5: A list selection stops at the first and last item; it does not wrap around. The list scrolls so that the selected item is visible.

## Screen

- C-6: The screen has four areas:

| Rows | Area |
|---|---|
| 1 | Tab bar |
| 2 to `H`-4 | Content panel, with the name of the selected tab as its title |
| `H`-3 to `H`-1 | Player panel, with the title `Player` |
| `H` | Status line |

- C-7: Panels and dialogs have a border with rounded corners (`╭ ╮ ╰ ╯`). One empty column separates the border from the text inside it, so panel text starts at column 3.
- C-8: The smallest supported terminal is 80x24. In a smaller one, the only text on the screen is `Terminal too small: <W>x<H> (need 80x24)`, starting at row 1, column 1 and cut off at the right edge. Only `q` and `Ctrl+C` work there.
- C-9: Resizing redraws the screen for the new size. The selected tab, the selection and an open dialog are kept.
- C-10: In the `scifi` theme, `scifi-theme` sets the colors and the border characters instead of the rounded corners of C-7 and the colors of this rule; the reversed video stays. The accent color is cyan in the dark theme and blue in the light theme. It is used for panel and dialog titles. The selected tab and the selected list item are shown in reversed video, so that color is never the only sign.

- C-24: A list row has three parts: a marker at column 3 (`•` or a space), the title from column 5, and an optional right-hand text that ends at column `W`-2. At least two spaces separate the title from the right-hand text; a longer title is cut as in C-12. The reversed video of the selected row covers columns 3 to `W`-2.
- C-25: Input and confirmation dialogs are 60 columns wide and 4 rows high, and centered on the screen. Their first row holds the input or the question, the second row the keys. An input that is wider than the dialog shows its end. When a question is too wide, only the title or name in it is cut, as in C-12, so that the rest of the question stays visible. `Backspace` deletes the last character.

## Text and messages

- C-11: Text width is counted in terminal cells: a full-width character takes two. A full-width character is never cut in half.
- C-12: A list item that is too wide for its row is cut and ends with `…`. Longer text, such as an episode description, wraps to the next row.
- C-13: Specs state screen text in English. From `ui-language` on, every screen text also exists in Japanese and Simplified Chinese. Text written to stderr is always English.
- C-14: The status line starts at column 2. It shows the key hints, or a message in their place. A message stays until the next key press or the next message.
- C-15: An error message has the form `<what failed>: <reason>`.

- C-26: Text from outside POC (feeds, `yt-dlp`, servers, file names) is shown with every control character and line break replaced by a space. Characters that terminals measure differently are shown in their normal form: half-width katakana as full-width katakana (`ﾗｼﾞｵ` as `ラジオ`), combined marks joined with their letter where Unicode has such a character, emoji without the variation selector U+FE0F, and words without soft hyphens (U+00AD). The characters U+202A to U+202E and U+2066 to U+2069, which change the text direction, also become spaces. The stored text is not changed.
- C-27: Every error message in the status line is also added to the log file as one line: the UTC time as `YYYY-MM-DDTHH:MM:SSZ`, a space and the English message. At startup a log file larger than 1 MB is emptied. A log that cannot be written is ignored.

## Background work

- C-16: Network, download and file work runs outside the UI thread. Keys keep working while a job is running.
- C-17: A failed job shows one error message. It does not stop other jobs or the app.

## Files

- C-18: POC uses these files. The `XDG_*` variable replaces the default directory when it is set and not empty.

| Purpose | Default path | Variable |
|---|---|---|
| Configuration | `~/.config/poc/config.toml` | `XDG_CONFIG_HOME` for `~/.config` |
| Subscriptions, positions, my lists | `~/.local/share/poc/library.json` | `XDG_DATA_HOME` for `~/.local/share` |
| Audio files | `~/.local/share/poc/media/` | `XDG_DATA_HOME` for `~/.local/share` |
| Log | `~/.local/state/poc/poc.log` | `XDG_STATE_HOME` for `~/.local/state` |
| MCP access token | `~/.local/share/poc/mcp-token` | `XDG_DATA_HOME` for `~/.local/share` |

On Windows, `%APPDATA%` replaces `~/.config`, and `%LOCALAPPDATA%` replaces `~/.local/share` and `~/.local/state` (`cross-platform`).

- C-19: A file that POC replaces or downloads is written under a temporary name in the same directory, then renamed. An interrupted write never damages the old file or looks finished.

## Command line and exit

- C-20: The program is named `poc` and takes no arguments.
- C-21: Exit codes:

| Code | Meaning |
|---|---|
| 0 | The user quit |
| 1 | Startup or runtime error |
| 2 | Wrong command-line arguments |
| 129 | Stopped by the signal SIGHUP (the terminal was closed) |
| 130 | Stopped by the signal SIGINT (`kill -INT`; the key `Ctrl+C` gives 0) |
| 143 | Stopped by the signal SIGTERM (`kill`) |

The codes 129, 130 and 143 do not exist on Windows, which has no signals (`cross-platform`).

- C-22: An error that ends the program writes one line to stderr: `poc: <message>`. Stdout stays empty.
- C-23: On every exit, including an error, a panic, SIGHUP, SIGINT or SIGTERM, POC first restores the terminal (normal mode, main screen, visible cursor) and only then writes to stderr. It writes nothing to stdout or stderr while the TUI (text user interface) is active. A panic keeps Rust's own message and exit code 101. A signal writes nothing to stderr. SIGKILL (`kill -9`) cannot be handled, so the terminal stays as it is. The same holds on Windows for every end from outside (`cross-platform`).
