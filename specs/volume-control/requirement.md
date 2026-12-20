---
type: Requirement
title: Volume control
description: Show the volume as a bar, mute with m, and keep volume and speed after a restart.
status: stable
generated: { by: claude-code/claude-opus-5-5, at: "2026-12-20T22:11:56Z" }
---

# Volume control

## Summary
The volume is easier to see and to control: a bar in the player panel, a mute key, and volume, mute and speed that survive a restart. It follows the [app-wide contract](../contract.md) and extends `audio-playback`.

## Functional Requirements
- FR-1: `m` mutes the sound and keeps the volume level. `m` again unmutes, back to that level. It works with or without a loaded item.
- FR-2: `+` or `-` while muted unmutes and changes the kept level by 5 % (`audio-playback` FR-7).
- FR-3: While muted, the player row shows `Mute` instead of `Vol <n>%` (`audio-playback` FR-16).
- FR-4: The bottom border of the player panel (row `H`-1) shows the volume bar from column 3: 10 cells, `▮` for every full 10 % of the level and `▯` for the rest, then one space; the border continues after it. While muted all 10 cells are `▯`. In the `scifi` theme the `▮` cells are RGB(255, 43, 214).
- FR-5: Volume, mute and speed are saved in `library.json` when they change and are used at the next start. Overrides `audio-playback` FR-8 for the start values and its Out of Scope item "Keeping speed and volume after a restart".
- FR-6: A saved volume that is not a multiple of 5 from 0 to 100, or a saved speed that is not a multiple of 0.1 from 0.5 to 2.0, is ignored and the default (100 %, 1.0x) is used.
- FR-7: The help dialog row of `-/+` becomes `-/+ m` with the description `Volume, mute`.

## File format
`library.json` has `"player": { "volume": <0-100>, "muted": <true|false>, "speed": <0.5-2.0> }`. It is left out while all three have their defaults (100, false, 1.0).

## Screen text

| English | Japanese | Simplified Chinese |
|---|---|---|
| `Mute` | `ミュート` | `静音` |
| `Volume, mute` | `音量・ミュート` | `音量、静音` |

## Acceptance Criteria
The terminal is 80x24, the theme is `dark` and the app uses an in-memory screen, unless stated.

- AC-1 (FR-4): When the app starts, then row 23 is `╰ ▮▮▮▮▮▮▮▮▮▮ ` followed by `─` up to `╯` at column 80, and the whole screen equals `specs/volume-control/main-80x24.txt`.
- AC-2 (FR-1, FR-3, FR-4): Given `E1` plays at 70 %, when the user presses `m`, then the sound is muted, row 22 ends with `Mute` at column 78 and row 23 starts with `╰ ▯▯▯▯▯▯▯▯▯▯ `. After `m` again, row 22 ends with `Vol 70%` and row 23 starts with `╰ ▮▮▮▮▮▮▮▯▯▯ `, and the sound has 70 %.
- AC-3 (FR-2): Given `E1` plays at 70 % and is muted, when the user presses `+`, then it is unmuted and row 22 ends with `Vol 75%`.
- AC-4 (FR-4): Given the volume 45 %, row 23 starts with `╰ ▮▮▮▮▯▯▯▯▯▯ `.
- AC-5 (FR-1): Given nothing is loaded, when the user presses `m`, then row 23 starts with `╰ ▯▯▯▯▯▯▯▯▯▯ `; when `E1` then starts, it plays muted and row 22 ends with `Mute`.
- AC-6 (FR-5): Given the user set 60 %, mute on and 1.3x and quit, when POC starts again, then `library.json` has `"player": {"volume": 60, "muted": true, "speed": 1.3}`, row 23 starts with `╰ ▯▯▯▯▯▯▯▯▯▯ `, and when `E1` plays, row 22 ends with `1.3x  Mute`.
- AC-7 (FR-6): Given `library.json` has `"player": {"volume": 63, "muted": false, "speed": 7}`, when the app starts and `E1` plays, then row 22 ends with `1.0x  Vol 100%`.
- AC-8 (FR-5): Given the defaults, when the library is saved, then it has no `player` key.
- AC-9 (FR-7): When the user presses `?`, then the screen equals `specs/volume-control/help-80x24.txt`.
- AC-10 (FR-4): Given `theme = "scifi"` and 30 %, the first three cells of the bar are RGB(255, 43, 214).
- AC-11 (FR-3): Given `language = "ja"`, `E1` plays and is muted, row 22 ends with `ミュート` at column 78.

## Effect on existing tests
- Tests that compare row 23 or a whole screen with a fixture now expect the volume bar. `specs/volume-control/main-80x24.txt` and `specs/volume-control/help-80x24.txt` replace `specs/app-shell/main-80x24.txt` and `specs/feed-subscription/help-80x24.txt`.

## Out of Scope
- A volume above 100 %, and changing the volume of the system.
- Separate volume for each podcast or track.
