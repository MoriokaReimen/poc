---
type: Requirement
title: Audio playback
description: Play downloaded episodes with pause, seek, speed, volume and resume.
status: stable
generated: { by: claude-code/claude-opus-5-5, at: "2026-12-20T11:33:22Z" }
---

# Audio playback

## Summary
POC decodes and plays the audio files itself. The player panel shows what is playing, and each episode continues where the user left it. It follows the [app-wide contract](../contract.md).

## Functional Requirements

### Playing
- FR-1: `Enter` on a downloaded episode, in an episode list or in the Downloads tab, plays it from its saved position. What was playing before stops.
- FR-2: `Enter` on an episode that is not downloaded requests its download (as `d` does) and plays it when the download finishes. Only the last such request counts: `Enter` on another item replaces it.
- FR-3: `Enter` on the episode that is playing or paused does nothing.
- FR-4: `Space` pauses and resumes. Without a loaded episode it does nothing.
- FR-5: `h` or `Left` goes back 10 seconds, at most to the start. `l` or `Right` goes forward 30 seconds. A jump to or past the end ends the episode.
- FR-6: `>` and `<` change the speed by 0.1, from 0.5x to 2.0x. The pitch of the sound stays the same at every speed.
- FR-7: `+` and `-` change the volume by 5 %, from 0 % to 100 %.
- FR-8: Speed and volume start at 1.0x and 100 % and are kept from one episode to the next.
- FR-9: MP3, AAC in MP4/M4A, FLAC, Ogg Vorbis and WAV files can be played. The content decides the format, not the name.

### Positions
- FR-10: The position in the episode is saved at pause, when another episode starts, when the user quits or a signal stops POC, and every 10 seconds while playing.
- FR-11: An episode that reaches its end counts as played: the time is saved as `played_at` and the position goes back to the start. Then the player is empty.
- FR-12: The state of a downloaded episode (`episode-download` FR-9) is `played` instead of `downloaded` once it was played to the end.

### Errors
- FR-13: When an episode cannot be played, `Cannot play <title>: <reason>` is shown and the player is empty. The reason is `unsupported format`, `file not found`, `no audio device`, `the audio device has stopped`, or the message of the audio library. The app and the file stay as they are.
- FR-14: POC starts and works without an audio device; only playing fails, as in FR-13.
- FR-15: Deleting the file or removing the podcast of the loaded episode stops it first.

### Player panel
- FR-16: Row `H`-2 shows, from column 3, `▶` while playing or `‖` while paused, a space and the title, cut as in C-12 with at least two spaces after it. The right-hand text ends at column `W`-2: a bar of 20 cells (`━` for the played part, rounded down, and `─` for the rest), two spaces, `<position> / <length>`, two spaces, `<speed>x`, two spaces, `Vol <n>%`.
- FR-17: Times are `<m>:<ss>` below one hour and `<h>:<mm>:<ss>` from one hour on. An unknown length is `--:--` and gives an empty bar.
- FR-18: The panel is updated at least once per second while playing.

## File format
In `library.json`, an episode can have `"position": <seconds>` and `"played_at": "<UTC time>"`.

## Screen text

| English | Japanese | Simplified Chinese |
|---|---|---|
| `played` | `再生済み` | `已播放` |
| `Vol` | `音量` | `音量` |
| `Cannot play <title>: <reason>` | `再生できません: <title>: <reason>` | `无法播放 <title>: <reason>` |
| `unsupported format` | `対応していない形式です` | `不支持的格式` |
| `file not found` | `ファイルが見つかりません` | `找不到文件` |
| `no audio device` | `音声デバイスがありません` | `没有音频设备` |
| `the audio device has stopped` | `音声デバイスが停止しました` | `音频设备已停止` |

## Acceptance Criteria
The library holds the podcast `Alpha` with `E1` and `E2` downloaded and `E3` not downloaded. The terminal is 80x24 and the episode list is open with `E1` selected. The audio output and the clock are fakes that record calls; `E1` is 45:00 long. The test delivers positions and the end of playback as events.

- AC-1 (FR-1, FR-16): When the user presses `Enter` and the position is 754 seconds, then row 22 has `▶ E1` from column 3 and ends at column 78 with `━━━━━───────────────  12:34 / 45:00  1.0x  Vol 100%`.
- AC-2 (FR-4, FR-10): Given AC-1, when the user presses `Space`, then the output is paused, row 22 starts with `‖ E1` and `library.json` has the position 754 for `E1`. `Space` again resumes.
- AC-3 (FR-5): Given `E1` plays at 5 seconds, when the user presses `h`, then the output seeks to 0. At 100 seconds, `l` seeks to 130 and `Left` to 90. At 2690 seconds, `l` ends the episode as in AC-6.
- AC-4 (FR-6, FR-8): Given `E1` plays, when the user presses `>` five times, then row 22 shows `1.5x`. After 20 more it shows `2.0x`, and after 30 times `<` it shows `0.5x`. When `E2` is then played, the speed is still 0.5.
- AC-5 (FR-7): Given `E1` plays, when the user presses `-`, then row 22 shows `Vol 95%`. After 30 more it shows `Vol 0%`, and after 30 times `+` it shows `Vol 100%`.
- AC-6 (FR-11, FR-12): Given `E1` plays, when it ends at 2026-12-20T10:00:00Z, then row 22 is `Nothing is playing` from column 3, the state of `E1` is `played`, and `library.json` has that time as `played_at` and no position or position 0.
- AC-7 (FR-1, FR-10): Given the saved position of `E2` is 60 and `E1` plays at 30 seconds, when the user plays `E2`, then the output starts `E2` at 60 seconds and the saved position of `E1` is 30.
- AC-8 (FR-2): When the user presses `Enter` on `E3`, then its download is requested and nothing plays yet; when it finishes, `E3` plays. If the user presses `Enter` on `E1` in between, then `E1` keeps playing when `E3` finishes.
- AC-9 (FR-13, FR-14): Given the output fails with `no device`, when the user presses `Enter`, then row 24 is ` Cannot play E1: no device` and row 22 is `Nothing is playing`. Given the file of `E1` was deleted outside POC, then the reason is `file not found`.
- AC-10 (FR-10): Given `E1` plays at 99 seconds, when the user presses `q`, then the saved position of `E1` is 99. The same holds for SIGTERM. Given no key is pressed, then the position is saved at least every 10 seconds of playing.
- AC-11 (FR-15): Given `E1` plays, when the user deletes its file in the Downloads tab, then the output is stopped and row 22 is `Nothing is playing`.
- AC-12 (FR-17): Given the length is 3725 seconds and the position 3600, then row 22 has `1:00:00 / 1:02:05`. Given the length is unknown and the position 5, then it has `0:05 / --:--` and the bar has no `━`.
- AC-13 (FR-6, FR-9): Given the fixture `tone.wav` (below) and the real decoding and speed code without an audio device, when it is rendered at 1.0x, 1.5x and 0.5x, then the length is 2 s, 1.33 s and 4 s, each within 5 %, and the tone stays at 440 Hz within 2 %.
- AC-14 (FR-9, FR-13): Given the real decoding code, when a text file with the name `x.mp3` is opened, then the reason is `unsupported format`.

The test creates `tone.wav` itself: 2 seconds of a 440 Hz sine, mono, 16 bit, 22,050 Hz.

## Out of Scope
- Keeping speed and volume after a restart.
- Choosing an audio device, an equalizer, chapters and a sleep timer.
- Media keys and desktop notifications.
