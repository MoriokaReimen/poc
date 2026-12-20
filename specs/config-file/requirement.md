---
type: Requirement
title: Configuration file
description: Read config.toml at startup, report mistakes in it, and choose a dark or light theme.
status: stable
generated: { by: claude-code/claude-opus-5-5, at: "2026-12-20T11:19:24Z" }
---

# Configuration file

## Summary
POC reads its settings from one TOML file. The first setting is the theme; each later feature adds its own settings here. It follows the [app-wide contract](../contract.md); C-18 gives the location of the file.

## Settings

| Key | Values | Default |
|---|---|---|
| `theme` | `"dark"`, `"light"` | `"dark"` |

## Functional Requirements
- FR-1: POC reads `poc/config.toml` in the directory `XDG_CONFIG_HOME`, or in `~/.config` when that variable is not set or is empty.
- FR-2: A missing file, an empty file and a missing key all give the default values.
- FR-3: `theme` sets the accent color: cyan for `"dark"`, blue for `"light"` (C-10). Nothing else changes: both themes keep the background and text colors of the terminal.
- FR-4: A mistake in the file stops startup with `poc: <path>:<line>: <reason>` and exit code 1. `<path>` is the full path of the file, `<line>` is counted from 1 and `<reason>` is the message of the TOML parser.
- FR-5: An unknown key is a mistake.
- FR-6: A file that exists but cannot be read stops startup with `poc: <path>: <reason>` and exit code 1. `<reason>` is the message of the operating system or the standard library.
- FR-7: When neither `XDG_CONFIG_HOME` nor `HOME` is set to a non-empty value, startup stops with `poc: HOME is not set` and exit code 1.
- FR-8: At startup, POC checks the command-line arguments first, then the configuration file, then the terminal.
- FR-9: POC never creates or changes the configuration file.

## Acceptance Criteria
AC-1 to AC-3 read the given text as the file content and draw on an 80x24 in-memory screen. From AC-4 on, the built program runs with pipes for stdin and stdout, `XDG_CONFIG_HOME` is a new temporary directory `<dir>`, `<path>` is `<dir>/poc/config.toml`, and stdout is always empty. Each stderr text ends with one newline.

- AC-1 (FR-2, FR-3): Given an empty file, when the app starts, then the panel titles `Podcasts` and `Player` are cyan.
- AC-2 (FR-3): Given the file `theme = "light"`, when the app starts, then the titles `Podcasts` and `Player` are blue, rows 1 to 24 equal `specs/app-shell/main-80x24.txt`, and no cell has a background color. After `?`, the title `Help` is blue.
- AC-3 (FR-3): Given the file `theme = "dark"`, when the app starts, then the titles `Podcasts` and `Player` are cyan and no cell has a background color.
- AC-4 (FR-2, FR-8, FR-9): Given `<dir>` is empty, when the program runs, then stderr is `poc: not a terminal`, the exit code is 1 and `<dir>` is still empty.
- AC-5 (FR-1, FR-4): Given `<path>` has the lines `# colors` and `theme = "blue"`, when the program runs, then stderr is `` poc: <path>:2: unknown variant `blue`, expected `dark` or `light` `` and the exit code is 1.
- AC-6 (FR-4): Given `<path>` has the lines `theme = "dark"` and `theme = "light"`, when the program runs, then stderr is `poc: <path>:2: duplicate key` and the exit code is 1.
- AC-7 (FR-5): Given `<path>` has the lines `theme = "dark"` and `thme = "light"`, when the program runs, then stderr is one line that starts with `` poc: <path>:2: unknown field `thme` `` and the exit code is 1. The rest of the line lists the known keys, which later features extend.
- AC-8 (FR-6): Given `<path>` is a directory, when the program runs, then stderr is `poc: <path>: Is a directory (os error 21)` and the exit code is 1.
- AC-9 (FR-1): Given `XDG_CONFIG_HOME` is empty, `HOME` is `<dir>` and `<dir>/.config/poc/config.toml` is `theme = 5`, when the program runs, then stderr is one line that starts with `poc: <dir>/.config/poc/config.toml:1: ` and the exit code is 1.
- AC-10 (FR-7): Given `XDG_CONFIG_HOME` and `HOME` are not set, when the program runs, then stderr is `poc: HOME is not set` and the exit code is 1.
- AC-11 (FR-8): Given the mistake of AC-5, when the program is run as `poc foo`, then stderr is `poc: unexpected argument: foo` and the exit code is 2.

## Effect on existing tests
- `ac_15_pipes_are_not_a_terminal` in `tests/app-shell.rs` must set `XDG_CONFIG_HOME` to an empty temporary directory. Otherwise it reads the real configuration of the user. What it asserts does not change.

## Out of Scope
- Settings for language, updates, downloads and auto-delete; the feature that uses a setting adds it.
- Reloading the file while POC runs, and a settings screen.
- Writing a sample configuration file.
- Custom colors, and detecting the background color of the terminal.
