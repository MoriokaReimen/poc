<img src="asset/icon.jpeg" alt="Podcast on Console icon" width="200">

# Podcast on Console

A podcast player for the terminal, written in Rust.

- Subscribe to RSS and Atom feeds, and check them for new episodes
- Download several episodes at once, and play them with seek, speed (0.5x to 2.0x) and volume; playback resumes where you stopped
- Make your own lists of episodes and tracks
- Download tracks and playlists from YouTube Music URLs with `yt-dlp`
- Delete played files automatically, by age and total size
- Live waveform, sound meter and download charts
- Mouse support, three themes, and texts in English, Japanese and Simplified Chinese

## Requirements

- Linux, macOS or Windows, and a terminal of at least 80x24
- To build: Rust 1.89 or later and a C compiler, and on Linux the ALSA development files (`libasound2-dev` on Debian and Ubuntu)
- Optional, for YouTube Music: [`yt-dlp`](https://github.com/yt-dlp/yt-dlp/wiki/Installation) and Deno or Node.js on the `PATH`

## Install and run

In this directory:

```sh
cargo install --path .
poc
```

To run it without installing, use `cargo run --release`.

Press `a` to add a feed URL, `Enter` to open the podcast, and `Enter` on an episode to download and play it.

## Keys

| Key | Action |
|---|---|
| `1`-`5`, `Tab`, `Shift+Tab` | Change the tab |
| `j`/`k`, arrows, `PageUp`/`PageDown`, `Home`/`End` | Move the selection |
| `Enter` | Open, or play (downloads first if needed) |
| `Esc` | Close or go back |
| `a` / `x` | Add / remove |
| `d` | Download |
| `r` | Check for updates |
| `/` | Search in the current list |
| `i` | Show the description of the selected episode |
| `Space` | Pause or resume |
| `h` / `l` | Back 10 s / forward 30 s |
| `-` / `+`, `m` | Volume, mute |
| `<` / `>` | Speed |
| `p` | Add to a list |
| `J` / `K`, `e` | Move an item in a list, rename a list |
| `Ctrl+V` | Paste into an input |
| `?` | Help |
| `q`, `Ctrl+C` | Quit |

## Configuration

Settings are read from `~/.config/poc/config.toml` (on Windows `%APPDATA%\poc\config.toml`). The file is optional; these are the defaults:

```toml
theme = "scifi"      # "scifi", "dark" or "light"
language = "auto"    # "auto" (from the locale), "en", "ja" or "zh-CN"

[download]
parallel = 3         # downloads at the same time, 1 to 10

[update]
on_startup = true
interval_minutes = 60    # 0: never check by time

[auto_delete]
enabled = true
played_after_days = 7    # 0: never delete by age
max_total_mb = 5000      # 0: no size limit

[mcp]
enabled = false      # true: let AI clients control POC
port = 7625          # 1024 to 65535
```

Auto-delete is on by default. It only deletes files that were played to the end, and never those of items in a list.

## Control it from Claude or Gemini (MCP)

While POC runs, it can serve the [Model Context Protocol](https://modelcontextprotocol.io) on this computer, so that an AI client can browse, play, download, edit your lists and remove things in it. Turn it on in `~/.config/poc/config.toml` and restart POC:

```toml
[mcp]
enabled = true
```

The first start creates an access token. Then add the server to your client, for Claude Code:

```sh
claude mcp add --transport http --scope user poc http://127.0.0.1:7625/mcp --header "Authorization: Bearer $(cat ~/.local/share/poc/mcp-token)"
```

or for Gemini CLI:

```sh
gemini mcp add --scope user --transport http --header "Authorization: Bearer $(cat ~/.local/share/poc/mcp-token)" poc http://127.0.0.1:7625/mcp
```

On Windows, run these in PowerShell with `$(cat $env:LOCALAPPDATA\poc\mcp-token)` in place of `$(cat ~/.local/share/poc/mcp-token)`.

The tools that remove something delete audio files without a dialog in POC, so let the client ask you before it uses them. The About tab shows whether the server runs. To change the port, set `port`, restart POC and add the server to the client again.

## Files

| Path | Content |
|---|---|
| `~/.config/poc/config.toml` | Settings |
| `~/.local/share/poc/library.json` | Subscriptions, positions and lists |
| `~/.local/share/poc/media/` | Audio files |
| `~/.local/share/poc/mcp-token` | Access token for AI clients |
| `~/.local/state/poc/poc.log` | Error log |

On Windows, text that the terminal pastes arrives as key presses. So paste only while an input is open, and without a line break.

On Windows, the settings are in `%APPDATA%\poc\` and all other files in `%LOCALAPPDATA%\poc\`.

`XDG_CONFIG_HOME`, `XDG_DATA_HOME` and `XDG_STATE_HOME` are respected.

## Development

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --all --check
```

GitHub Actions runs the tests on Linux, macOS and Windows. Pushing a tag such as `v0.1.0` also publishes a release with the programs for all three.

`asset/icon.ico`, the icon of `poc.exe`, is made from `asset/icon.jpeg`:

```sh
magick asset/icon.jpeg -define icon:auto-resize=256,128,64,48,32,16 asset/icon.ico
```

The requirements of each feature are in [`specs/`](specs/index.md).

## License

[MIT](LICENSE). Only download content that you have the right to download.
