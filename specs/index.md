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
