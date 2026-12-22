---
okf_version: "0.3"
title: Podcast on Console specs
description: Requirements for Podcast on Console features and the app-wide contract. Use it to find what a feature must do.
---

# Podcast on Console specs

## Contract

* [App-wide contract](contract.md) - Keys, screen layout, messages, files and exit codes that every feature follows.

## Features

* [App shell](app-shell/requirement.md) - Start the app, switch between four empty tabs, show help and quit cleanly.
* [Signal exit](signal-exit/requirement.md) - Restore the terminal when POC is stopped by a signal such as kill.
* [Configuration file](config-file/requirement.md) - Read config.toml at startup, report mistakes in it, and choose a dark or light theme.
* [UI language](ui-language/requirement.md) - Show the interface in English, Japanese or Simplified Chinese.
* [Feed subscription](feed-subscription/requirement.md) - Subscribe to podcast feeds by URL, browse their episodes and remove them.
* [Episode download](episode-download/requirement.md) - Download episodes in the background, several at once, with progress.
* [Audio playback](audio-playback/requirement.md) - Play downloaded episodes with pause, seek, speed, volume and resume.
* [My list](my-list/requirement.md) - Create, edit and play own lists of episodes and tracks.
* [Feed update check](feed-update-check/requirement.md) - Look for new episodes at startup, at a fixed interval and by key.
* [YouTube Music download](youtube-music-download/requirement.md) - Download tracks and playlists from a YouTube Music URL with yt-dlp.
* [Auto-delete](auto-delete/requirement.md) - Delete played files after some days and keep the downloads under a size limit.
* [Sci-fi theme and icons](scifi-theme/requirement.md) - Add a sci-fi theme that becomes the default, and plain Unicode icons for new, downloading and downloaded items.
* [Volume control](volume-control/requirement.md) - Show the volume as a bar, mute with m, and keep volume and speed after a restart.
* [Easy controls](easy-controls/requirement.md) - Show the keys of the current view, explain empty tabs, add page keys and mouse support.
* [List search](list-search/requirement.md) - Find an item of the current list by typing a part of its title.
* [Episode description](episode-description/requirement.md) - Read the description of an episode in a dialog, loaded from its feed.
* [Charts](charts/requirement.md) - Show a live sound meter in the player, and download speed, download progress and storage use as charts.
* [Player wave](player-wave/requirement.md) - Show a live waveform of the playing sound in a player panel that grows to a third of the screen while an item is loaded.
* [URL paste](url-paste/requirement.md) - Paste text into input dialogs from the terminal, the clipboard or the mouse selection.
* [About tab](about-tab/requirement.md) - Add a fifth tab with the version, file locations, yt-dlp status, a library summary and a chart of listening time.
* [MCP server](mcp-server/requirement.md) - Let AI clients such as Claude Code and Gemini CLI see and control the running app over a local MCP server.
* [Cross-platform](cross-platform/requirement.md) - Run POC on Linux, macOS and Windows, and test and release it for all three with GitHub Actions.
