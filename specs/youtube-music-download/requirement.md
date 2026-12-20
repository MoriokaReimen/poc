---
type: Requirement
title: YouTube Music download
description: Download tracks and playlists from a YouTube Music URL with yt-dlp.
status: stable
generated: { by: claude-code/claude-opus-5-5, at: "2026-12-20T11:33:22Z" }
---

# YouTube Music download

## Summary
The user pastes the URL of a track or playlist. POC lets the external program `yt-dlp` download the audio, and the tracks then behave like episodes. It follows the [app-wide contract](../contract.md).

The user may only download what they have the right to download. POC does not bypass DRM (digital rights management).

## Functional Requirements

### Adding
- FR-1: `a` in the YouTube Music tab opens an input dialog with the title `Add YouTube Music URL`.
- FR-2: Accepted are `http` and `https` URLs of the hosts `music.youtube.com`, `www.youtube.com`, `youtube.com`, `m.youtube.com` (`/watch` with the parameter `v`, or `/playlist` with the parameter `list`) and `youtu.be/<id>`. Anything else shows `Invalid YouTube URL: <text>` and keeps the dialog open. An empty input does nothing.
- FR-3: A `/watch` URL is one track, also when it has a `list` parameter. Video and playlist IDs may contain only `A`-`Z`, `a`-`z`, `0`-`9`, `-` and `_`.
- FR-4: `Enter` closes the dialog, shows `Loading <url>` and asks `yt-dlp` for the titles in the background.
- FR-5: The tracks found are added at the end of the list in playlist order, and each is queued for download at once. Tracks that are already in the list are skipped. `Added tracks: <n>` is shown.
- FR-6: When loading fails, nothing is added and `Cannot load <url>: <reason>` is shown.

### Downloading
- FR-7: Tracks use the queue, the limit, the progress, the states, the `.part` rule and the messages of `episode-download`. `d` downloads a track again that failed or whose file was deleted.
- FR-8: POC asks `yt-dlp` for stereo AAC in an M4A file, so that neither `ffmpeg` nor a conversion is needed. If a track has no such format, its download fails with the reason of `yt-dlp`.
- FR-9: POC starts `yt-dlp` from `PATH` without a shell, ignores the user's `yt-dlp` configuration, and allows Deno and Node as JavaScript runtimes.
- FR-10: Without `yt-dlp` the reason is `yt-dlp is not installed, see https://github.com/yt-dlp/yt-dlp/wiki/Installation`. Every other part of POC works.
- FR-11: When `yt-dlp` fails, the reason is its last line that starts with `ERROR:`, without `ERROR: ` and without a leading `[...] <id>: `. If there is no such line, it is `yt-dlp exited with <code>`.
- FR-16: POC stops `yt-dlp` and uses the reason `yt-dlp timed out` when a download has no output for 3 minutes at its start or for 30 seconds later, or when loading titles takes more than 5 minutes.
- FR-12: Cancelling a download, quitting, and a signal (C-21) also stop the `yt-dlp` processes that POC started.

### Using tracks
- FR-13: The tab shows one row per track: its title, and its state as right-hand text.
- FR-14: `Enter`, `p` and `d` work on a track as on an episode, here, in the Downloads tab and in a my list. Position and played time are kept as for episodes.
- FR-15: `x` on a track asks `Remove "<title>"?` in a dialog with the title `Remove track`. Confirming cancels its download, deletes its file, removes the track and shows `Removed: <title>`. A track that is in a my list keeps its file and stays in that list, as in `my-list` FR-17 and FR-18.

## File format
`library.json` has `"tracks": [{"id": "<video id>", "title": "..."}]`, with the same optional keys as an episode.

## Screen text

| English | Japanese | Simplified Chinese |
|---|---|---|
| `Add YouTube Music URL` | `YouTube MusicのURLを追加` | `添加 YouTube Music 地址` |
| `Invalid YouTube URL: <text>` | `無効なYouTubeのURL: <text>` | `无效的 YouTube 地址: <text>` |
| `Added tracks: <n>` | `追加した曲: <n>` | `已添加曲目: <n>` |
| `Remove track` | `曲を削除` | `删除曲目` |
| `yt-dlp is not installed, see <url>` | `yt-dlpがインストールされていません: <url>` | `未安装 yt-dlp，请参阅 <url>` |
| `yt-dlp exited with <code>` | `yt-dlpが終了コード<code>で終了しました` | `yt-dlp 已退出，代码 <code>` |
| `yt-dlp timed out` | `yt-dlpが応答しません` | `yt-dlp 超时` |

## Acceptance Criteria
The library is empty, the YouTube Music tab is open and the terminal is 80x24, unless stated. In AC-1 to AC-8 loads and downloads are fakes. AC-9 to AC-13 use the real code that starts `yt-dlp`, with a small shell script as `yt-dlp` in a temporary directory that is passed in or is the only entry added to `PATH`.

- AC-1 (FR-1, FR-4, FR-5): When the user adds `https://music.youtube.com/watch?v=abc_-123456&list=RDx` and the result is the track `Song 曲`, then one track with the ID `abc_-123456` was asked for, row 24 is ` Added tracks: 1`, row 3 has `Song 曲` from column 5, and its download is requested.
- AC-2 (FR-5): When the user adds a playlist with three tracks, one of which is already in the list, then two are added in playlist order, row 24 is ` Added tracks: 2` and two downloads are requested.
- AC-3 (FR-2): When the user enters `https://example.com/watch?v=abc`, then row 24 is ` Invalid YouTube URL: https://example.com/watch?v=abc` and the dialog stays open. The same holds for `abc`, `https://www.youtube.com/watch`, `https://youtu.be/`, `https://music.youtube.com.example.com/watch?v=abc` and `https://youtu.be/a$b`.
- AC-4 (FR-2, FR-3): `https://youtu.be/abc?t=5`, `https://www.youtube.com/watch?x=1&v=abc` and `http://m.youtube.com/watch?v=abc` are accepted as the track `abc`, and `https://music.youtube.com/playlist?list=PL_1` as the playlist `PL_1`.
- AC-5 (FR-6): When loading fails with `Video unavailable`, then row 24 is ` Cannot load <url>: Video unavailable`, cut as in C-12, and no track is added.
- AC-6 (FR-7, FR-13): Given `parallel = 1` and a running episode download, when a track is added, then its state is `queued`. When it runs at half, its state is `50%`; after it finishes, it is `downloaded`.
- AC-7 (FR-14): Given a downloaded track, when the user presses `Enter`, then it plays. When the user adds it to a my list after an episode, it plays after that episode.
- AC-8 (FR-15): Given a downloaded track, when the user presses `x` and `y`, then row 3 is `No tracks yet` and its file is deleted. Given it is in a my list, then its file exists and it can be played from the list.
- AC-9 (FR-8, FR-9): Given a script that records its arguments, when the track `-abc` is downloaded, then `--ignore-config` and the format selection for stereo AAC in M4A are among them, and the URL is the last argument, after `--`.
- AC-10 (FR-7): Given a script that prints progress lines and writes the file, when a track is downloaded, then progress events arrive and the file has its final name.
- AC-11 (FR-11): Given a script that writes `WARNING: x` and `ERROR: [youtube] abc: Video unavailable` to stderr and exits with 1, then the reason is `Video unavailable`. Given one that writes nothing and exits with 3, then it is `yt-dlp exited with 3`.
- AC-12 (FR-10): Given `PATH` has no `yt-dlp`, when a URL is added, then the reason is `yt-dlp is not installed, see https://github.com/yt-dlp/yt-dlp/wiki/Installation`.
- AC-13 (FR-12): Given a script that runs for 60 seconds, when its download is cancelled, then the process has ended within 2 seconds and no `.part` file is left.

## Out of Scope
- Searching YouTube, signing in, and private playlists.
- Installing or updating `yt-dlp`.
- Cover pictures, artist and album data, and other audio formats.
- Keeping a playlist in step with YouTube after it was added.
