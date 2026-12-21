//! Acceptance tests of `specs/charts/requirement.md`.

mod common;

use std::f32::consts::TAU;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{
    ENTER, TempDir, Tui, cells, columns, episode, key, list_row, panel_row, panel_top, podcast,
    press, wheel_down,
};
use poc::{
    Action, AudioOutput, AudioPlayer, Config, DownloadedFile, Event, ItemState, Library, PlayError,
    PlaybackCommand, PlaybackEvent, PlayerSettings, Samples,
};
use ratatui::crossterm::event::KeyCode;
use ratatui::style::Color;

const ALPHA: &str = "https://a.example/feed";
const MAGENTA: Color = Color::Rgb(255, 43, 214);
/// The band levels of AC-1, and the cells that they give.
const LEVELS: [f32; 16] = [
    -70.0, -60.0, -52.5, -45.0, -37.5, -30.0, -22.5, -15.0, -7.5, 0.0, -61.0, -59.0, -8.0, -7.0,
    -3.0, -100.0,
];
const METER: &str = " ▁▂▃▄▅▆▇██ ▁▇██ ";

/// `Alpha` with `E1` to `E3`; `E1` is downloaded as `file` with `size` bytes.
fn library_with(file: &str, size: u64) -> Library {
    let mut episodes = vec![
        episode("E1", "2026-12-05"),
        episode("E2", "2026-12-04"),
        episode("E3", "2026-12-03"),
    ];
    episodes[0].state = ItemState {
        file: Some(file.to_owned()),
        size: Some(size),
        downloaded_at: Some("2026-12-19T10:00:00Z".parse().unwrap()),
        ..ItemState::default()
    };
    Library {
        podcasts: vec![podcast(ALPHA, "Alpha", episodes)],
        ..Library::default()
    }
}

/// The library of AC-5: `E1` is one downloaded file of 1,200,000,000 bytes.
fn library() -> Library {
    library_with("e1.mp3", 1_200_000_000)
}

/// The app on an 80x24 screen with `config` as file content, `dark` unless it says otherwise.
fn start(config: &str, library: Library) -> Tui {
    Tui::new(80, 24, Config::parse(config).unwrap(), library)
}

/// The app with `config` as it is, the `scifi` theme by default.
fn start_themed(config: &str, library: Library) -> Tui {
    Tui::themed(80, 24, Config::parse(config).unwrap(), library)
}

/// Opens `Alpha` and plays `E1`, and returns the command that the app gives the player.
#[track_caller]
fn play_e1(tui: &mut Tui) -> PlaybackCommand {
    tui.send(ENTER);
    let actions = tui.send(ENTER);
    let [Action::Playback(command @ PlaybackCommand::Play { .. })] = &actions[..] else {
        panic!("not one `Play`: {actions:?}");
    };
    command.clone()
}

fn id_of(command: &PlaybackCommand) -> u64 {
    match command {
        PlaybackCommand::Play { id, .. } => *id,
        command => panic!("{command:?}"),
    }
}

fn levels(id: u64, levels: [f32; 16]) -> Event {
    Event::Playback(PlaybackEvent::SoundLevels {
        id,
        levels,
        wave: vec![0.0; 1024],
    })
}

/// The top border of the player panel, 80 cells wide, with `meter` at columns 62 to 77.
fn player_top(meter: &str) -> String {
    format!("╭ Player {} {meter} ─╮", "─".repeat(51))
}

/// Opens `Alpha`, starts the download of `E2` and returns its ID. `E1` stays selected in the
/// Downloads tab only when nothing runs, so this leaves the episode list open.
#[track_caller]
fn download_e2(tui: &mut Tui) -> u64 {
    tui.send(ENTER);
    tui.send(key('j'));
    download_selected(tui)
}

#[track_caller]
fn download_selected(tui: &mut Tui) -> u64 {
    let actions = tui.send(key('d'));
    let [Action::Download { id, .. }] = actions[..] else {
        panic!("not one download: {actions:?}");
    };
    id
}

fn progress(id: u64, received: u64, total: Option<u64>) -> Event {
    Event::DownloadProgress {
        id,
        received,
        total,
    }
}

fn tick(seconds: u64) -> Event {
    Event::Tick(Duration::from_secs(seconds))
}

/// A row of the Downloads tab with `side` as border: `label` from column 3, `middle` from column
/// 12 and `right` ending at column 78.
fn side_chart_row(side: char, label: &str, middle: &str, right: &str) -> String {
    let left = format!("{label}{}{middle}", " ".repeat(9 - cells(label)));
    let gap = " ".repeat(76 - cells(&left) - cells(right));
    format!("{side} {left}{gap}{right} {side}")
}

fn chart_row(label: &str, middle: &str, right: &str) -> String {
    side_chart_row('│', label, middle, right)
}

/// The storage gauge with `full` cells of 40 used.
fn gauge(full: usize) -> String {
    "▰".repeat(full) + &"▱".repeat(40 - full)
}

/// The sparkline with `values` at its right end.
fn sparkline(values: &str) -> String {
    " ".repeat(50 - cells(values)) + values
}

// Sound meter

#[test]
fn ac_1_meter_shows_the_band_levels_in_the_player_border() {
    let mut tui = start("", library());
    let id = id_of(&play_e1(&mut tui));
    assert_eq!(tui.send(levels(id, LEVELS)), []);
    let row = tui.row(16);
    assert_eq!(row, player_top(METER));
    assert_eq!(columns(&tui, 16, 1, 9), "╭ Player ");
    assert_eq!(columns(&tui, 16, 61, 61), " ");
    assert_eq!(columns(&tui, 16, 62, 77), METER);
    assert_eq!(columns(&tui, 16, 78, 80), " ─╮");
}

#[test]
fn ac_1_new_levels_replace_the_old_ones() {
    let mut tui = start("", library());
    let id = id_of(&play_e1(&mut tui));
    tui.send(levels(id, LEVELS));
    tui.send(levels(id, [0.0; 16]));
    assert_eq!(tui.row(16), player_top(&"█".repeat(16)));
    tui.send(levels(id, [-90.0; 16]));
    assert_eq!(tui.row(16), player_top(&" ".repeat(16)));
}

#[test]
fn ac_2_paused_player_border_looks_as_before() {
    let mut tui = start("", library());
    let id = id_of(&play_e1(&mut tui));
    tui.send(levels(id, LEVELS));
    tui.send(key(' '));
    assert_eq!(tui.row(16), panel_top("Player", 80));
    // Levels that were already on their way.
    tui.send(levels(id, LEVELS));
    assert_eq!(tui.row(16), panel_top("Player", 80));

    tui.send(key(' '));
    tui.send(levels(id, [0.0; 16]));
    assert_eq!(tui.row(16), player_top(&"█".repeat(16)));
}

#[test]
fn fr_1_no_meter_with_nothing_loaded() {
    let mut tui = start("", library());
    assert_eq!(tui.send(levels(0, LEVELS)), []);
    assert_eq!(tui.row(21), panel_top("Player", 80));
}

#[test]
fn fr_1_meter_goes_when_the_item_ends() {
    let mut tui = start("", library());
    let id = id_of(&play_e1(&mut tui));
    tui.send(levels(id, LEVELS));
    let time = "2026-12-20T10:00:00Z".parse().unwrap();
    tui.send(Event::Playback(PlaybackEvent::Ended { id, time }));
    assert_eq!(tui.row(21), panel_top("Player", 80));
    // Late levels of the ended playback.
    tui.send(levels(id, LEVELS));
    assert_eq!(tui.row(21), panel_top("Player", 80));
}

/// The meter is at columns `W`-18 to `W`-3 of row `H`-`P` (player-wave FR-2).
#[test]
fn fr_1_meter_follows_the_terminal_size() {
    let mut tui = Tui::new(100, 30, Config::default(), library());
    let id = id_of(&play_e1(&mut tui));
    tui.send(levels(id, LEVELS));
    let expected = format!("╭ Player {} {METER} ─╮", "─".repeat(71));
    assert_eq!(tui.row(20), expected);
    assert_eq!(columns(&tui, 20, 82, 97), METER);
}

/// The cells of the meter in row 16 that are not spaces have `color`.
#[track_caller]
fn assert_meter_color(tui: &Tui, color: Color) {
    let buffer = tui.buffer();
    for x in 61..77 {
        let cell = &buffer[(x, 15)];
        if cell.symbol() != " " {
            assert_eq!(cell.fg, color, "column {}", x + 1);
        }
    }
}

#[test]
fn fr_4_meter_has_the_accent_color_in_dark_and_light() {
    for (config, color) in [
        ("theme = \"dark\"", Color::Cyan),
        ("theme = \"light\"", Color::Blue),
    ] {
        let mut tui = start_themed(config, library());
        let id = id_of(&play_e1(&mut tui));
        tui.send(levels(id, LEVELS));
        assert_eq!(tui.row(16), player_top(METER), "{config}");
        assert_meter_color(&tui, color);
    }
}

#[test]
fn fr_4_meter_is_magenta_in_scifi() {
    let mut tui = start_themed("", library());
    let id = id_of(&play_e1(&mut tui));
    tui.send(levels(id, LEVELS));
    let expected = format!("╔ Player {} {METER} ═╗", "═".repeat(51));
    assert_eq!(tui.row(16), expected);
    assert_meter_color(&tui, MAGENTA);
}

// The real player, without an audio device

/// Keeps the samples that the player gives the output.
struct FakeOutput(Arc<Mutex<Option<Samples>>>);

impl AudioOutput for FakeOutput {
    fn start(&mut self, samples: Samples) -> Result<(), PlayError> {
        *self.0.lock().unwrap() = Some(samples);
        Ok(())
    }

    fn stop(&mut self) {
        *self.0.lock().unwrap() = None;
    }
}

/// Gives `command` of the app to the real player for the files in `media`, takes `seconds` of
/// sound from the output as a device would, and returns the events that the player sent.
fn play_for(media: &Path, command: PlaybackCommand, seconds: f64) -> Vec<Event> {
    let samples = Arc::new(Mutex::new(None));
    let (sender, events): (_, Receiver<io::Result<Event>>) = channel();
    let output = Box::new(FakeOutput(samples.clone()));
    let mut player = AudioPlayer::new(media.to_owned(), output, move |event| {
        let _ = sender.send(Ok(Event::Playback(event)));
    });
    player.handle(command);
    let taken = samples.lock().unwrap().take();
    let count = (seconds * 48_000.0) as usize * 2;
    taken
        .expect("the player has not started")
        .take(count)
        .for_each(drop);
    events.try_iter().map(Result::unwrap).collect()
}

/// The level events among `events`.
fn level_events(events: &[Event]) -> Vec<[f32; 16]> {
    let levels = events.iter().filter_map(|event| match event {
        Event::Playback(PlaybackEvent::SoundLevels { levels, .. }) => Some(*levels),
        _ => None,
    });
    levels.collect()
}

/// Writes 2 seconds of a mono 16-bit WAV file with a sine of `frequency` and `amplitude` at 48 kHz.
fn write_sine(path: &Path, frequency: f32, amplitude: f32) {
    let rate = 48_000_u32;
    let step = TAU * frequency / rate as f32;
    let mut data = Vec::new();
    for i in 0..2 * rate {
        let sample = amplitude * (step * (i % rate) as f32).sin();
        data.extend(((sample * f32::from(i16::MAX)) as i16).to_le_bytes());
    }
    let mut wav = Vec::new();
    wav.extend(b"RIFF");
    wav.extend((36 + data.len() as u32).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16_u32.to_le_bytes());
    wav.extend(1_u16.to_le_bytes());
    wav.extend(1_u16.to_le_bytes());
    wav.extend(rate.to_le_bytes());
    wav.extend((rate * 2).to_le_bytes());
    wav.extend(2_u16.to_le_bytes());
    wav.extend(16_u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend((data.len() as u32).to_le_bytes());
    wav.extend(data);
    fs::write(path, wav).unwrap();
}

/// The directory of the 2 seconds of a 440 Hz tone that `audio-playback` uses.
fn audio_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/audio")
}

/// AC-3: the cell of the band from 979.8 Hz to 1,389.2 Hz (the 9th, column 70) is `█`, and no
/// other cell is above `▃`.
#[test]
fn ac_3_sine_of_1000_hz_fills_only_its_band() {
    let dir = TempDir::new("ac_3");
    write_sine(&dir.0.join("e1.wav"), 1000.0, 0.5);
    let mut tui = start("", library_with("e1.wav", 192_044));
    let command = play_e1(&mut tui);

    let events = play_for(&dir.0, command, 1.0);

    let last = level_events(&events)
        .pop()
        .unwrap_or_else(|| panic!("no levels: {events:?}"));
    for event in events {
        tui.send(event);
    }
    assert_eq!(columns(&tui, 16, 70, 70), "█", "{last:?}");
    for column in (62..=77).filter(|&column| column != 70) {
        let cell = columns(&tui, 16, column, column);
        assert!(
            [" ", "▁", "▂", "▃"].contains(&cell.as_str()),
            "{column}: {last:?}"
        );
    }
}

/// AC-4: one second of sound, counted in samples as the device takes them, brings at least 10
/// level events, and the app takes each of them.
#[test]
fn ac_4_levels_reach_the_app_10_times_per_second() {
    let mut tui = start("", library_with("tone.mp3", 8385));
    let command = play_e1(&mut tui);
    let id = id_of(&command);

    let events = play_for(&audio_dir(), command, 1.0);

    let count = events
        .iter()
        .filter(|event| matches!(event, Event::Playback(PlaybackEvent::SoundLevels { id: of, .. }) if *of == id))
        .count();
    assert!(count >= 10, "{count} level events: {events:?}");
    for event in events {
        assert_eq!(tui.send(event), []);
    }
    // 440 Hz is in band 6 of 16 (343.8 Hz to 487.4 Hz), column 67.
    assert_ne!(columns(&tui, 16, 67, 67), " ");
}

/// AC-4 at another speed: the time is that of the sound that plays, not of the file.
#[test]
fn ac_4_levels_come_10_times_per_second_at_1_5x() {
    let mut library = library_with("tone.mp3", 8385);
    library.player = PlayerSettings {
        speed: 15,
        ..PlayerSettings::default()
    };
    let mut tui = start("", library);
    let command = play_e1(&mut tui);

    let events = play_for(&audio_dir(), command, 1.0);

    let count = level_events(&events).len();
    assert!(count >= 10, "{count} level events");
}

/// FR-2: the levels are those before the volume, so they show sound also at volume 0.
#[test]
fn fr_2_levels_do_not_depend_on_the_volume() {
    for (volume, muted) in [(0, false), (100, true)] {
        let mut library = library_with("tone.mp3", 8385);
        library.player = PlayerSettings {
            volume,
            muted,
            ..PlayerSettings::default()
        };
        let mut tui = start("", library);
        let command = play_e1(&mut tui);

        let events = play_for(&audio_dir(), command, 1.0);

        let last = level_events(&events)
            .pop()
            .unwrap_or_else(|| panic!("no levels: {events:?}"));
        // 440 Hz is in band 6.
        assert!(last[5] >= -60.0, "{volume} {muted}: {last:?}");
        for event in events {
            tui.send(event);
        }
        assert_ne!(columns(&tui, 16, 67, 67), " ", "{volume} {muted}");
    }
}

// Downloads tab

/// AC-5: rows 2 to 20 of the Downloads tab with one downloaded file and no downloads.
#[test]
fn ac_5_downloads_tab_shows_speed_and_storage() {
    let mut tui = start("", library());
    tui.send(key('4'));
    let rows = tui.rows();
    let mut expected = vec![panel_top("Downloads", 80), list_row("E1", "✓ 1200 MB")];
    expected.extend((4..=17).map(|_| panel_row("", 80)));
    expected.push(chart_row("Speed", "", "0 KB/s"));
    expected.push(chart_row(
        "Storage",
        &(gauge(9) + "  1200 MB / 5000 MB"),
        "",
    ));
    expected.push(format!("╰{}╯", "─".repeat(78)));
    assert_eq!(rows[1..20], expected);
    assert_eq!(columns(&tui, 18, 3, 7), "Speed");
    assert_eq!(columns(&tui, 18, 73, 78), "0 KB/s");
    assert_eq!(columns(&tui, 19, 3, 9), "Storage");
    assert_eq!(columns(&tui, 19, 12, 51), gauge(9));
    assert_eq!(columns(&tui, 19, 52, 70), "  1200 MB / 5000 MB");
}

/// AC-6: each tick ends a second; the bytes are the differences of the progress events.
#[test]
fn ac_6_sparkline_shows_the_bytes_of_each_second() {
    let mut tui = start("", library());
    let id = download_e2(&mut tui);
    tui.send(key('4'));
    tui.send(tick(0));
    for (second, received) in (1..).zip([0, 1000, 3000, 7000, 15_000]) {
        tui.send(progress(id, received, Some(1_000_000_000)));
        tui.send(tick(second));
    }
    assert_eq!(columns(&tui, 18, 57, 61), " ▁▂▄█");
    assert_eq!(
        tui.row(18),
        chart_row("Speed", &sparkline(" ▁▂▄█"), "8 KB/s")
    );
}

#[test]
fn fr_7_bytes_of_all_downloads_add_up() {
    let mut tui = start("", library());
    let e2 = download_e2(&mut tui);
    tui.send(key('j'));
    let e3 = download_selected(&mut tui);
    tui.send(key('4'));
    tui.send(progress(e2, 1000, None));
    tui.send(progress(e3, 2000, Some(10_000)));
    tui.send(tick(1));
    assert_eq!(tui.row(18), chart_row("Speed", &sparkline("█"), "3 KB/s"));
}

/// The chart moves on with each second also without any bytes, and seconds without a tick are 0.
#[test]
fn fr_7_seconds_without_bytes_or_ticks_are_empty() {
    let mut tui = start("", library());
    let id = download_e2(&mut tui);
    tui.send(key('4'));
    tui.send(progress(id, 4000, None));
    tui.send(tick(1));
    tui.send(progress(id, 6000, None));
    // The computer slept for 3 seconds.
    tui.send(tick(5));
    assert_eq!(
        tui.row(18),
        chart_row("Speed", &sparkline("█▄   "), "0 KB/s")
    );
    tui.send(progress(id, 7000, None));
    tui.send(tick(6));
    assert_eq!(
        tui.row(18),
        chart_row("Speed", &sparkline("█▄   ▂"), "1 KB/s")
    );
}

/// The bytes before the end count; a finished download adds none later.
#[test]
fn fr_7_finished_download_counts_all_its_bytes() {
    let mut tui = start("", library());
    let id = download_e2(&mut tui);
    tui.send(key('4'));
    tui.send(progress(id, 2000, Some(4500)));
    let time = "2026-12-20T10:00:00Z".parse().unwrap();
    let file = DownloadedFile {
        name: "e2.mp3".to_owned(),
        size: 4500,
    };
    tui.send(Event::DownloadFinished {
        id,
        time,
        result: Ok(file),
    });
    tui.send(tick(1));
    assert_eq!(tui.row(18), chart_row("Speed", &sparkline("█"), "4 KB/s"));
    tui.send(tick(2));
    assert_eq!(tui.row(18), chart_row("Speed", &sparkline("█ "), "0 KB/s"));
}

/// The bytes before the cancel count; progress that arrives after it does not.
#[test]
fn fr_7_cancelled_download_keeps_its_bytes() {
    let mut tui = start("", library());
    let id = download_e2(&mut tui);
    tui.send(key('4'));
    tui.send(progress(id, 5000, Some(1_000_000)));
    assert_eq!(tui.send(key('x')), [Action::CancelDownload(id)]);
    tui.send(progress(id, 9000, Some(1_000_000)));
    tui.send(tick(1));
    assert_eq!(tui.row(18), chart_row("Speed", &sparkline("█"), "5 KB/s"));
    tui.send(tick(2));
    assert_eq!(tui.row(18), chart_row("Speed", &sparkline("█ "), "0 KB/s"));
}

/// The chart counts while another tab is open.
#[test]
fn fr_7_bytes_count_in_every_tab() {
    let mut tui = start("", library());
    let id = download_e2(&mut tui);
    tui.send(progress(id, 3000, None));
    tui.send(tick(1));
    tui.send(key('4'));
    assert_eq!(tui.row(18), chart_row("Speed", &sparkline("█"), "3 KB/s"));
}

#[test]
fn ac_7_speed_from_1_mb_per_second_on_is_in_mb() {
    let mut tui = start("", library());
    let id = download_e2(&mut tui);
    tui.send(key('4'));
    tui.send(progress(id, 1_250_000, Some(10_000_000)));
    tui.send(tick(1));
    assert_eq!(tui.row(18), chart_row("Speed", &sparkline("█"), "1.2 MB/s"));
}

#[test]
fn ac_8_without_a_limit_only_the_size_is_shown() {
    for config in [
        "[auto_delete]\nmax_total_mb = 0",
        "[auto_delete]\nenabled = false",
    ] {
        let mut tui = start(config, library());
        tui.send(key('4'));
        assert_eq!(tui.row(19), chart_row("Storage", "1200 MB", ""), "{config}");
        assert_eq!(columns(&tui, 19, 12, 18), "1200 MB", "{config}");
    }
}

#[test]
fn ac_9_gauge_is_full_above_the_limit() {
    let mut tui = start("", library_with("e1.mp3", 6_000_000_000));
    tui.send(key('4'));
    let expected = chart_row("Storage", &(gauge(40) + "  6000 MB / 5000 MB"), "");
    assert_eq!(tui.row(19), expected);
}

/// FR-9: `<n>` is the size of all files together, rounded up.
#[test]
fn fr_9_storage_counts_every_downloaded_file() {
    let mut library = library_with("e1.mp3", 1_500_000);
    library.podcasts[0].episodes[1].state = ItemState {
        file: Some("e2.mp3".to_owned()),
        size: Some(1_000_001),
        downloaded_at: Some("2026-12-18T10:00:00Z".parse().unwrap()),
        ..ItemState::default()
    };
    let mut tui = start("[auto_delete]\nmax_total_mb = 100", library);
    tui.send(key('4'));
    // 2,500,001 bytes of 100 MB are 1.0000004 40ths.
    let expected = chart_row("Storage", &(gauge(1) + "  3 MB / 100 MB"), "");
    assert_eq!(tui.row(19), expected);
}

#[test]
fn ac_10_running_download_has_a_gauge_in_the_downloads_tab() {
    let mut tui = start("", library());
    let id = download_e2(&mut tui);
    tui.send(progress(id, 450, Some(1000)));
    // Overrides only the rows of the Downloads tab.
    assert_eq!(tui.row(4), list_row("E2", "↓ 45%  2026-12-04"));
    tui.send(key('4'));
    assert_eq!(tui.row(3), list_row("E2", "↓ ▰▰▰▰▱▱▱▱▱▱ 45%"));
    assert_eq!(columns(&tui, 3, 63, 78), "↓ ▰▰▰▰▱▱▱▱▱▱ 45%");
    assert_eq!(tui.row(4), list_row("E1", "✓ 1200 MB"));
}

#[test]
fn ac_10_download_of_unknown_size_shows_megabytes() {
    let mut tui = start("", library());
    let id = download_e2(&mut tui);
    tui.send(key('4'));
    tui.send(progress(id, 3_000_000, None));
    assert_eq!(tui.row(3), list_row("E2", "↓ 3 MB"));
}

/// `Alpha` with `E1` to `E20`, all downloaded with 1,000,000 bytes, `E1` the newest.
fn twenty_files() -> Library {
    let episodes = (1..=20).map(|n| {
        let mut episode = episode(&format!("E{n}"), "");
        let time = format!("2026-12-01T10:{:02}:00Z", 59 - n);
        episode.state = ItemState {
            file: Some(format!("e{n}.mp3")),
            size: Some(1_000_000),
            downloaded_at: Some(time.parse().unwrap()),
            ..ItemState::default()
        };
        episode
    });
    Library {
        podcasts: vec![podcast(ALPHA, "Alpha", episodes.collect())],
        ..Library::default()
    }
}

/// Checks that rows 3 to 16 show `E<first>` to `E<first + 13>`, and that row 17 is empty.
#[track_caller]
fn assert_shown_from(tui: &Tui, first: usize) {
    let rows = tui.rows();
    let expected: Vec<String> = (first..first + 14)
        .map(|n| list_row(&format!("E{n}"), "✓ 1 MB"))
        .collect();
    assert_eq!(rows[2..16], expected);
    assert_eq!(rows[16], panel_row("", 80));
}

#[test]
fn ac_11_list_shows_14_rows_and_scrolls_within_them() {
    let mut tui = start("", twenty_files());
    tui.send(key('4'));
    assert_shown_from(&tui, 1);
    assert_eq!(tui.selected_rows(), [3]);

    for _ in 0..13 {
        tui.send(key('j'));
    }
    assert_eq!(tui.selected_rows(), [16]);
    assert_shown_from(&tui, 1);
    tui.send(key('j'));
    assert_eq!(tui.selected_rows(), [16]);
    assert_shown_from(&tui, 2);

    tui.send(press(KeyCode::End));
    assert_eq!(tui.selected_rows(), [16]);
    assert_shown_from(&tui, 7);
    assert_eq!(tui.row(18), chart_row("Speed", "", "0 KB/s"));
}

/// easy-controls: a page is the 14 rows that the list shows.
#[test]
fn ac_11_page_keys_move_by_14_rows() {
    let mut tui = start("", twenty_files());
    tui.send(key('4'));
    tui.send(press(KeyCode::PageDown));
    // `E15`: the view has moved by one row (easy-controls FR-6).
    assert_eq!(tui.selected_rows(), [16]);
    assert_shown_from(&tui, 2);
    tui.send(press(KeyCode::PageDown));
    // `E20`, the last one.
    assert_eq!(tui.selected_rows(), [16]);
    assert_shown_from(&tui, 7);
    tui.send(press(KeyCode::PageUp));
    assert_eq!(tui.selected_rows(), [3]);
    assert_shown_from(&tui, 6);
}

/// easy-controls: a click selects the row that is shown; the empty row and the charts hold none.
#[test]
fn ac_11_clicks_hit_the_14_rows_only() {
    let mut tui = start("", twenty_files());
    tui.send(key('4'));
    assert_eq!(tui.click(10, 16), []);
    assert_eq!(tui.selected_rows(), [16]);
    tui.send(press(KeyCode::Home));
    for row in [17, 18, 19] {
        let before = tui.rows();
        assert_eq!(tui.click(10, row), [], "row {row}");
        assert_eq!(tui.rows(), before, "row {row}");
        assert_eq!(tui.selected_rows(), [3], "row {row}");
    }
    for _ in 0..14 {
        tui.send(wheel_down(10, 5));
    }
    assert_eq!(tui.selected_rows(), [16]);
    assert_shown_from(&tui, 2);
}

#[test]
fn ac_12_chart_labels_in_chinese() {
    let mut tui = start("language = \"zh-CN\"", library());
    tui.send(key('4'));
    assert!(tui.row(18).starts_with("│ 速度"), "{}", tui.row(18));
    assert!(tui.row(19).starts_with("│ 存储"), "{}", tui.row(19));
    assert_eq!(tui.row(18), chart_row("速度", "", "0 KB/s"));
    let storage = gauge(9) + "  1200 MB / 5000 MB";
    assert_eq!(tui.row(19), chart_row("存储", &storage, ""));
}

#[test]
fn fr_6_fr_9_chart_labels_in_japanese() {
    let mut tui = start("language = \"ja\"", library());
    tui.send(key('4'));
    assert_eq!(tui.row(18), chart_row("速度", "", "0 KB/s"));
    let storage = gauge(9) + "  1200 MB / 5000 MB";
    assert_eq!(tui.row(19), chart_row("容量", &storage, ""));
}

/// The charts in the `scifi` theme: the same text between double lines.
#[test]
fn fr_5_charts_in_scifi() {
    let mut tui = start_themed("", library());
    let id = download_e2(&mut tui);
    tui.send(key('4'));
    tui.send(progress(id, 2000, None));
    tui.send(tick(1));
    let rows = tui.rows();
    assert_eq!(rows[16], format!("║{}║", " ".repeat(78)));
    let speed = side_chart_row('║', "Speed", &sparkline("█"), "2 KB/s");
    assert_eq!(rows[17], speed);
    let storage = gauge(9) + "  1200 MB / 5000 MB";
    assert_eq!(rows[18], side_chart_row('║', "Storage", &storage, ""));
    assert_eq!(rows[19], format!("╚{}╝", "═".repeat(78)));
}
