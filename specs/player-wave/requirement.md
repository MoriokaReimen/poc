---
type: Requirement
title: Player wave
description: Show a live waveform of the playing sound in a player panel that grows to a third of the screen while an item is loaded.
status: stable
generated: { by: claude-code/claude-opus-5-5, at: "2026-12-22T06:00:00Z" }
---

# Player wave

## Summary
While an item is loaded, the player panel grows to a third of the screen and shows the sound that plays as a moving waveform above the player row. It follows the [app-wide contract](../contract.md) and extends `audio-playback`, `volume-control` and `charts`.

`P` is the height of the player panel: `H` / 3, rounded down, while an item is loaded (playing or paused), and 3 otherwise.

## Functional Requirements

### Layout
- FR-1: The player panel uses the rows `H`-`P` to `H`-1 and the content panel the rows 2 to `H`-`P`-1. With nothing loaded this is the layout of C-6. Overrides contract C-6 while an item is loaded.
- FR-2: The player row stays on row `H`-2 (`audio-playback` FR-16) and the volume bar on the bottom border, row `H`-1 (`volume-control` FR-4). The title `Player` and the sound meter are on the top border, row `H`-`P`. Overrides the row `H`-3 of `charts` FR-1.
- FR-3: The wave area is the rows `H`-`P`+1 to `H`-3, columns 3 to `W`-2.
- FR-4: The Downloads tab keeps its empty row and the two chart rows directly above the bottom border of the content panel: the speed chart on row `H`-`P`-3, the storage chart on row `H`-`P`-2, the empty row on `H`-`P`-4, and the list on the rows 3 to `H`-`P`-5. Overrides the rows of `charts` FR-5, FR-6 and FR-9 while an item is loaded.
- FR-5: Page keys (`easy-controls` FR-6) move by the number of list rows that are visible at that moment. When the content panel gets smaller, the selected item stays visible (C-5).

### Waveform
- FR-6: While an item plays, the wave area shows the last 1024 samples of the sound, the mean of both channels, after the speed change and before the volume: volume and mute do not change it.
- FR-7: The waveform is drawn with braille characters, 2 dots per column and 4 per row. The first sample is in the leftmost dot column and the last sample in the rightmost one; the samples between are spread evenly. The value 1.0 is the top dot row, -1.0 the bottom dot row and 0 the middle, rounded down (row 3 of the 5 wave rows of an 80x24 screen holds 0 in its third dot row). Values above 1.0 or below -1.0 are drawn as 1.0 or -1.0. Each two neighbouring samples are joined by a straight line of dots.
- FR-8: The waveform is updated together with the sound meter, at least 10 times per second while playing.
- FR-9: While paused, and before the first samples of the loaded item arrive, the wave area is empty.
- FR-10: In the `scifi` theme the waveform is RGB(255, 43, 214); otherwise it has the accent color.

## Acceptance Criteria
The terminal is 80x24, the theme is `dark` and the app uses an in-memory screen, unless stated. Samples come from the test, not from a real device.

- AC-1 (FR-1): Given nothing is loaded, the screen equals the fixture of the latest feature (`easy-controls` / `volume-control`): rows 21 to 23 are the player panel.
- AC-2 (FR-1, FR-2, FR-3): Given `E1` plays, then row 15 is the bottom border of the content panel (`╰`, `─`, `╯` at column 80), row 16 starts with `╭ Player `, rows 17 to 21 start with `│` and end with `│` at column 80, row 22 starts with `│ ▶ E1` and row 23 starts with `╰ ▮▮▮▮▮▮▮▮▮▮ `.
- AC-3 (FR-1): Given an 80x25 terminal and `E1` plays, the player panel is rows 17 to 24 and row 25 is the status line; given 80x30, it is rows 21 to 29.
- AC-4 (FR-1): Given `E1` plays and then playback ends with nothing after it, row 21 starts with `╭ Player ` again.
- AC-5 (FR-6, FR-7): Given `E1` plays and 1024 samples of 0 arrive, then row 19 columns 3 to 78 are 76 `⠤` and rows 17, 18, 20 and 21 have only spaces at columns 3 to 78.
- AC-6 (FR-7): Given 1024 samples of 1.0 arrive, row 17 columns 3 to 78 are 76 `⠉`; given 1024 samples of -1.0, row 21 columns 3 to 78 are 76 `⣀`; given 1024 samples of 2.0, row 17 columns 3 to 78 are 76 `⠉`.
- AC-7 (FR-7): Given 512 samples of 1.0 followed by 512 samples of -1.0, then row 17 has `⠉` at column 3 and a space at column 78, and row 21 has `⣀` at column 78 and a space at column 3.
- AC-8 (FR-9): Given `E1` plays with samples shown, when the user presses `Space`, then rows 17 to 21 have only spaces at columns 3 to 78; the panel stays on rows 16 to 23.
- AC-9 (FR-6): Given a playing file, the audio player sends 1024 samples with each sound level report, the newest last; their values do not change with the volume.
- AC-10 (FR-8): Given `E1` plays, the samples reach App at least 10 times in one second of played sound.
- AC-11 (FR-10): Given `theme = "scifi"`, `E1` plays and samples of 0 arrive, the `⠤` cells are RGB(255, 43, 214).
- AC-12 (FR-2): Given `E1` plays and the sound meter has levels, then row 16 has the meter at columns 62 to 77 as in `charts` AC-1.
- AC-13 (FR-4): Given the Downloads tab and `E1` plays, then row 12 is empty inside the borders, row 13 starts with `│ Speed` and row 14 with `│ Storage`.
- AC-14 (FR-5): Given a podcast with 40 episodes, its list open and `E17` selected, when the user presses `Enter` and `E17` plays, then `E17` is still selected and visible within rows 3 to 14; then, with `n` episode rows visible, `PageDown` selects `E<17+n>`.
- AC-15 (FR-2): Given `E1` plays with a length of 2700 s, when the user clicks the sixth cell of the progress bar on row 22, then it seeks to 675 s.

## Effect on existing tests
- Tests that check rows 16 to 21 or the content panel while an item is loaded now see the taller player panel; tests of the sound meter (`charts` AC-1, AC-2) find it on row 16 instead of row 21.
- Tests that build `Event::SoundLevels` also give its samples.

## Out of Scope
- A waveform while paused, a frozen waveform, or a waveform of the system sound.
- Scaling the waveform to the volume, or zooming it.
- A taller panel while nothing is loaded.
