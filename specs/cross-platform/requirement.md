---
type: Requirement
title: Cross-platform
description: Run POC on Linux, macOS and Windows, and test and release it for all three with GitHub Actions.
status: stable
generated: { by: claude-code/claude-opus-5-6, at: "2026-12-22T14:36:00Z" }
---

# Cross-platform

## Summary
POC builds and runs on Linux, macOS and Windows. GitHub Actions tests every change on all three and publishes the programs for a version tag. It follows the [app-wide contract](../contract.md); C-18, C-21 and C-23 name what differs on Windows.

## Functional Requirements

### Program
- FR-1: On macOS, POC behaves as on Linux, with the same paths, signals and exit codes.
- FR-2: On Windows, the configuration file is `poc\config.toml` in the directory `XDG_CONFIG_HOME`, or in `APPDATA` when that variable is not set or is empty.
- FR-3: On Windows, `library.json`, `media` and `mcp-token` are in `poc` in the directory `XDG_DATA_HOME`, or in `LOCALAPPDATA` when that variable is not set or is empty.
- FR-4: On Windows, `poc.log` is in `poc` in the directory `XDG_STATE_HOME`, or in `LOCALAPPDATA` when that variable is not set or is empty.
- FR-5: On Windows, startup stops with exit code 1 and `poc: APPDATA is not set` when FR-2 gives no directory, or `poc: LOCALAPPDATA is not set` when FR-3 gives none. `HOME` is not used. This overrides `config-file` FR-7 there.
- FR-6: On Windows, a file name in `library.json` that contains `\` or `:` is not allowed, as one that contains `/`. It could lead out of the directory `media`.
- FR-7: On Windows, cancelling a download, a timeout and quitting end `yt-dlp` and every process that it has started at once. They also end when POC itself is ended in any way.
- FR-8: On Windows, a new `mcp-token` gets the access rights of its directory, which only the user and administrators can read inside `LOCALAPPDATA`. Elsewhere the mode stays 0600. This overrides `mcp-server` FR-4 there.
- FR-9: On Windows, clicks and the wheel work as in `easy-controls`. They are turned on at startup and off again at the end.
- FR-10: On Windows, there are no signals: closing the terminal window ends POC at once. What was saved before stays valid (C-19).
- FR-16: On Windows, there is no bracketed paste, which crossterm does not support there. Text that the terminal pastes arrives as key presses, so a line break in it submits an input. This overrides `url-paste` FR-1 to FR-3 for such a paste; FR-4 of it is unchanged.
- FR-11: `poc.exe` has the picture of `asset/icon.jpeg` as its icon.

### GitHub Actions
- FR-12: A push to `master` and a pull request run `cargo fmt --all --check` on Linux, and clippy, the unit tests and the integration tests on Linux, macOS and Windows.
- FR-13: Linux runs every test. Tests that need a pseudo-terminal, `/proc` or a shell script as `yt-dlp` run only on Linux; tests of Unix error texts, paths with `/`, named pipes, file names that Windows does not allow, or file modes run only on Unix. All others run on all three.
- FR-14: Pushing a tag `v*` runs the same checks. Only when all pass, it publishes a GitHub Release of that tag with `poc-<tag>-<target>.tar.gz` for `x86_64-unknown-linux-gnu` and `aarch64-apple-darwin`, and `poc-<tag>-x86_64-pc-windows-msvc.zip`. Each holds the program and `LICENSE`.
- FR-15: Text files are checked out with LF line endings on every system, because tests compare fixtures exactly.

## Acceptance Criteria
Tests of AC-2 to AC-6 exist only in builds for Windows. The program runs with pipes for stdin and stdout, and stdout is always empty.

- AC-1 (FR-1): On Linux and macOS, all existing acceptance tests that FR-13 lets run there pass unchanged.
- AC-2 (FR-2, FR-5): Given `XDG_CONFIG_HOME` is empty and `<dir>\poc\config.toml` is `theme = 5` with `APPDATA` as `<dir>`, when the program runs, then stderr is one line that starts with `poc: <dir>\poc\config.toml:1: ` and the exit code is 1. Given neither variable is set, then stderr is `poc: APPDATA is not set` and the exit code is 1.
- AC-3 (FR-3, FR-5): Given an empty `XDG_DATA_HOME` and `LOCALAPPDATA` as `<dir>` with the text `x` in `<dir>\poc\library.json`, when the program runs, then stderr is one line that starts with `poc: <dir>\poc\library.json: ` and the exit code is 1. Given neither variable is set, then stderr is `poc: LOCALAPPDATA is not set` and the exit code is 1.
- AC-4 (FR-2, FR-3, FR-4): Given no `XDG_*` variable, `APPDATA=C:\r` and `LOCALAPPDATA=C:\l`, the four paths of the About tab are `C:\r\poc\config.toml`, `C:\l\poc\library.json`, `C:\l\poc\media` and `C:\l\poc\poc.log`.
- AC-5 (FR-6): Given a `library.json` whose downloaded file is `..\library.json` or `C:x`, when POC prepares the media directory, then the item has no file and nothing is deleted.
- AC-6 (FR-7): Given a `yt-dlp` that starts a second process and waits, when the download is cancelled, then both processes have ended when the download reports its end.
- AC-7 (FR-8): Given no token file, when the MCP server starts, then `mcp-token` has 64 hexadecimal digits. On Unix its mode is 0600.
- AC-8 (FR-11): The built `poc.exe` contains an icon resource with the sizes 16, 32, 48, 64, 128 and 256.

FR-9, FR-10, FR-12, FR-14, FR-15 and FR-16 have no automated test: they need a real Windows terminal or GitHub.

## Effect on existing specs and tests
- `contract.md` C-18, C-21 and C-23 name the differences on Windows.
- The assertions of existing tests do not change. Those that FR-13 names get a `cfg` attribute.

## Out of Scope
- Installers, package managers, code signing and notarization.
- Programs for 32-bit systems, Linux on ARM, Windows on ARM and Intel Macs.
- Letting `yt-dlp` delete its temporary directory on Windows when it is stopped.
- Restoring the terminal on Windows after `Ctrl+Break`.
