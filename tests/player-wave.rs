//! Acceptance tests of `specs/player-wave/requirement.md`.

mod common;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

use common::{
    ENTER, MAIN, TempDir, Tui, cells, columns, episode, fixture, key, list_row, panel_row,
    panel_top, podcast, press,
};
use poc::{
    Action, AudioOutput, AudioPlayer, Config, Event, ItemState, Library, PlayError,
    PlaybackCommand, PlaybackEvent, PlayerSettings, Samples,
};
use ratatui::crossterm::event::KeyCode;
use ratatui::style::Color;

const ALPHA: &str = "https://a.example/feed";
const MAGENTA: Color = Color::Rgb(255, 43, 214);
/// The band levels of `charts` AC-1, and the cells that they give.
const LEVELS: [f32; 16] = [
    -70.0, -60.0, -52.5, -45.0, -37.5, -30.0, -22.5, -15.0, -7.5, 0.0, -61.0, -59.0, -8.0, -7.0,
    -3.0, -100.0,
];
const METER: &str = " ▁▂▃▄▅▆▇██ ▁▇██ ";
/// Levels that give a meter of spaces only.
const QUIET: [f32; 16] = [-100.0; 16];

/// A downloaded file of `size` bytes.
fn downloaded(file: &str, size: u64) -> ItemState {
    ItemState {
        file: Some(file.to_owned()),
        size: Some(size),
        downloaded_at: Some("2026-12-19T10:00:00Z".parse().unwrap()),
        ..ItemState::default()
    }
}

/// `Alpha` with `E1` to `E3`; `E1` is downloaded as `file` with `size` bytes.
fn library_with(file: &str, size: u64) -> Library {
    let mut episodes = vec![
        episode("E1", "2026-12-05"),
        episode("E2", "2026-12-04"),
        episode("E3", "2026-12-03"),
    ];
    episodes[0].state = downloaded(file, size);
    Library {
        podcasts: vec![podcast(ALPHA, "Alpha", episodes)],
        ..Library::default()
    }
}

/// `E1` is one downloaded file of 1,200,000,000 bytes, as in `charts` AC-5.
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

/// Presses `Enter` on the selected episode and returns the `Play` command that the app gives.
#[track_caller]
fn play_selected(tui: &mut Tui) -> PlaybackCommand {
    let actions = tui.send(ENTER);
    let [Action::Playback(command @ PlaybackCommand::Play { .. })] = &actions[..] else {
        panic!("not one `Play`: {actions:?}");
    };
    command.clone()
}

/// Opens `Alpha` and plays `E1`, and returns the command that the app gives the player.
#[track_caller]
fn play_e1(tui: &mut Tui) -> PlaybackCommand {
    tui.send(ENTER);
    play_selected(tui)
}

fn id_of(command: &PlaybackCommand) -> u64 {
    match command {
        PlaybackCommand::Play { id, .. } => *id,
        command => panic!("{command:?}"),
    }
}

/// The app on 80x24 with `E1` playing, and the ID of its playback.
fn playing() -> (Tui, u64) {
    let mut tui = start("", library());
    let id = id_of(&play_e1(&mut tui));
    (tui, id)
}

fn sound(id: u64, levels: [f32; 16], wave: Vec<f32>) -> Event {
    Event::Playback(PlaybackEvent::SoundLevels { id, levels, wave })
}

/// A sound report of `id` with a quiet meter and the 1024 samples of `wave`.
fn samples(id: u64, wave: Vec<f32>) -> Event {
    assert_eq!(wave.len(), 1024);
    sound(id, QUIET, wave)
}

fn same(value: f32) -> Vec<f32> {
    vec![value; 1024]
}

/// Columns 3 to 78 of `row`: the wave area of that row.
fn wave_row(tui: &Tui, row: u16) -> String {
    columns(tui, row, 3, 78)
}

/// A row of the wave area with `wave` in its columns 3 to 78.
fn wave_line(wave: &str) -> String {
    assert_eq!(cells(wave), 76);
    format!("│ {wave} │")
}

fn spaces() -> String {
    " ".repeat(76)
}

/// Checks that the wave area of an 80x24 screen, rows 17 to 21, is empty.
#[track_caller]
fn assert_empty_wave(tui: &Tui) {
    for row in 17..=21 {
        assert_eq!(tui.row(row), panel_row("", 80), "row {row}");
    }
}

fn bottom_border() -> String {
    format!("╰{}╯", "─".repeat(78))
}

// Layout

#[test]
fn ac_1_nothing_loaded_equals_the_fixture() {
    let tui = Tui::with_library(Library::default());
    assert_eq!(tui.rows(), fixture(MAIN));
    assert!(tui.row(21).starts_with("╭ Player "), "{}", tui.row(21));
    assert!(tui.row(23).starts_with("╰ ▮▮▮▮▮▮▮▮▮▮ "), "{}", tui.row(23));
}

/// FR-1 with a podcast open and nothing loaded: the content panel ends on row 20.
#[test]
fn fr_1_nothing_loaded_keeps_the_player_on_rows_21_to_23() {
    let mut tui = start("", library());
    tui.send(ENTER);
    assert_eq!(tui.row(20), bottom_border());
    assert_eq!(tui.row(21), panel_top("Player", 80));
    assert_eq!(tui.row(16), panel_row("", 80));
}

#[test]
fn ac_2_playing_item_makes_the_player_panel_8_rows_high() {
    let (tui, _) = playing();
    assert_eq!(tui.row(15), bottom_border());
    assert_eq!(columns(&tui, 15, 80, 80), "╯");
    assert_eq!(tui.row(16), panel_top("Player", 80));
    assert!(tui.row(16).starts_with("╭ Player "));
    for row in 17..=21 {
        let text = tui.row(row);
        assert_eq!(columns(&tui, row as u16, 1, 1), "│", "row {row}");
        assert_eq!(columns(&tui, row as u16, 80, 80), "│", "row {row}");
        assert_eq!(text, panel_row("", 80), "row {row}");
    }
    assert!(tui.row(22).starts_with("│ ▶ E1"), "{}", tui.row(22));
    assert!(tui.row(23).starts_with("╰ ▮▮▮▮▮▮▮▮▮▮ "), "{}", tui.row(23));
}

#[test]
fn ac_3_player_panel_on_80x25() {
    let mut tui = Tui::new(80, 25, Config::default(), library());
    let status = tui.row(25);
    play_e1(&mut tui);
    assert_eq!(tui.row(16), bottom_border());
    assert!(tui.row(17).starts_with("╭ Player "), "{}", tui.row(17));
    for row in 18..=22 {
        assert_eq!(tui.row(row), panel_row("", 80), "row {row}");
    }
    assert!(tui.row(23).starts_with("│ ▶ E1"), "{}", tui.row(23));
    assert!(tui.row(24).starts_with("╰ ▮▮▮▮▮▮▮▮▮▮ "), "{}", tui.row(24));
    assert!(!status.starts_with('│'), "{status}");
    assert!(!tui.row(25).starts_with(['│', '╰']), "{}", tui.row(25));
}

/// AC-3: on 80x30, `P` = 30 / 3 = 10, so the player panel is rows 20 to 29.
#[test]
fn ac_3_player_panel_on_80x30_is_a_third_of_the_screen() {
    let mut tui = Tui::new(80, 30, Config::default(), library());
    play_e1(&mut tui);
    assert_eq!(tui.row(19), bottom_border());
    assert!(tui.row(20).starts_with("╭ Player "), "{}", tui.row(20));
    for row in 21..=27 {
        assert_eq!(tui.row(row), panel_row("", 80), "row {row}");
    }
    assert!(tui.row(28).starts_with("│ ▶ E1"), "{}", tui.row(28));
    assert!(tui.row(29).starts_with("╰ ▮▮▮▮▮▮▮▮▮▮ "), "{}", tui.row(29));
    assert!(!tui.row(30).starts_with(['│', '╰']), "{}", tui.row(30));
}

#[test]
fn ac_4_player_panel_shrinks_when_playback_ends() {
    let (mut tui, id) = playing();
    tui.send(samples(id, same(0.0)));
    let time = "2026-12-20T10:00:00Z".parse().unwrap();
    tui.send(Event::Playback(PlaybackEvent::Ended { id, time }));
    assert_eq!(tui.row(21), panel_top("Player", 80));
    assert_eq!(tui.row(20), bottom_border());
    for row in 16..=19 {
        assert!(!tui.row(row).contains('⠤'), "row {row}: {}", tui.row(row));
    }
    // Late samples of the ended playback.
    tui.send(samples(id, same(0.0)));
    assert_eq!(tui.row(21), panel_top("Player", 80));
}

/// FR-1: a paused item is still loaded.
#[test]
fn fr_1_paused_item_keeps_the_tall_panel() {
    let (mut tui, _) = playing();
    tui.send(key(' '));
    assert_eq!(tui.row(15), bottom_border());
    assert_eq!(tui.row(16), panel_top("Player", 80));
    assert!(tui.row(22).contains(" E1 "), "{}", tui.row(22));
}

// Waveform

#[test]
fn ac_5_silence_is_a_line_in_the_middle() {
    let (mut tui, id) = playing();
    assert_eq!(tui.send(samples(id, same(0.0))), []);
    assert_eq!(wave_row(&tui, 19), "⠤".repeat(76));
    assert_eq!(tui.row(19), wave_line(&"⠤".repeat(76)));
    for row in [17, 18, 20, 21] {
        assert_eq!(wave_row(&tui, row), spaces(), "row {row}");
        assert_eq!(tui.row(row.into()), panel_row("", 80), "row {row}");
    }
}

#[test]
fn ac_6_full_scale_is_the_top_dot_row() {
    let (mut tui, id) = playing();
    tui.send(samples(id, same(1.0)));
    assert_eq!(tui.row(17), wave_line(&"⠉".repeat(76)));
    for row in 18..=21 {
        assert_eq!(wave_row(&tui, row), spaces(), "row {row}");
    }
}

#[test]
fn ac_6_negative_full_scale_is_the_bottom_dot_row() {
    let (mut tui, id) = playing();
    tui.send(samples(id, same(-1.0)));
    assert_eq!(tui.row(21), wave_line(&"⣀".repeat(76)));
    for row in 17..=20 {
        assert_eq!(wave_row(&tui, row), spaces(), "row {row}");
    }
}

#[test]
fn ac_6_values_beyond_full_scale_are_clamped() {
    let (mut tui, id) = playing();
    tui.send(samples(id, same(2.0)));
    assert_eq!(tui.row(17), wave_line(&"⠉".repeat(76)));
    for row in 18..=21 {
        assert_eq!(wave_row(&tui, row), spaces(), "row {row}");
    }
    tui.send(samples(id, same(-5.0)));
    assert_eq!(tui.row(21), wave_line(&"⣀".repeat(76)));
    for row in 17..=20 {
        assert_eq!(wave_row(&tui, row), spaces(), "row {row}");
    }
}

#[test]
fn ac_7_first_sample_is_left_and_last_sample_is_right() {
    let (mut tui, id) = playing();
    let mut wave = vec![1.0; 512];
    wave.extend([-1.0; 512]);
    tui.send(samples(id, wave));
    assert_eq!(columns(&tui, 17, 3, 3), "⠉");
    assert_eq!(columns(&tui, 17, 78, 78), " ");
    assert_eq!(columns(&tui, 21, 78, 78), "⣀");
    assert_eq!(columns(&tui, 21, 3, 3), " ");
    // The two halves are joined: every wave row has dots in the middle.
    for row in 17..=21 {
        assert_ne!(columns(&tui, row, 39, 42), "    ", "row {row}");
    }
}

/// FR-7: the samples are spread evenly over the 152 dot columns: the first half on the left half.
#[test]
fn fr_7_samples_are_spread_evenly() {
    let (mut tui, id) = playing();
    let mut wave = vec![1.0; 512];
    wave.extend([-1.0; 512]);
    tui.send(samples(id, wave));
    assert_eq!(columns(&tui, 17, 3, 39), "⠉".repeat(37));
    assert_eq!(columns(&tui, 21, 42, 78), "⣀".repeat(37));
    assert_eq!(columns(&tui, 17, 42, 78), " ".repeat(37));
    assert_eq!(columns(&tui, 21, 3, 39), " ".repeat(37));
}

/// FR-8: new samples replace the old ones.
#[test]
fn fr_8_new_samples_replace_the_old_ones() {
    let (mut tui, id) = playing();
    tui.send(samples(id, same(1.0)));
    tui.send(samples(id, same(-1.0)));
    assert_eq!(tui.row(21), wave_line(&"⣀".repeat(76)));
    assert_eq!(wave_row(&tui, 17), spaces());
}

#[test]
fn ac_8_pause_empties_the_wave_area() {
    let (mut tui, id) = playing();
    tui.send(samples(id, same(0.0)));
    assert_eq!(wave_row(&tui, 19), "⠤".repeat(76));
    tui.send(key(' '));
    assert_empty_wave(&tui);
    assert_eq!(tui.row(15), bottom_border());
    assert_eq!(tui.row(16), panel_top("Player", 80));
    assert!(tui.row(23).starts_with("╰ ▮▮▮▮▮▮▮▮▮▮ "), "{}", tui.row(23));
}

/// FR-9: samples that were on their way when the user paused are not shown.
#[test]
fn fr_9_late_samples_while_paused_are_not_shown() {
    let (mut tui, id) = playing();
    tui.send(key(' '));
    tui.send(samples(id, same(0.0)));
    assert_empty_wave(&tui);

    tui.send(key(' '));
    tui.send(samples(id, same(1.0)));
    assert_eq!(tui.row(17), wave_line(&"⠉".repeat(76)));
}

#[test]
fn fr_9_wave_area_is_empty_before_the_first_samples() {
    let (tui, _) = playing();
    assert_empty_wave(&tui);
}

/// FR-9: the samples of the item before do not show for the next one.
#[test]
fn fr_9_next_item_starts_with_an_empty_wave_area() {
    let mut library = library();
    library.podcasts[0].episodes[1].state = downloaded("e2.mp3", 1000);
    let mut tui = start("", library);
    let first = id_of(&play_e1(&mut tui));
    tui.send(samples(first, same(0.0)));
    tui.send(key('j'));
    let second = id_of(&play_selected(&mut tui));
    assert_ne!(first, second);
    assert_empty_wave(&tui);
    // Late samples of the first item.
    tui.send(samples(first, same(0.0)));
    assert_empty_wave(&tui);
}

#[test]
fn ac_11_wave_is_magenta_in_scifi() {
    let mut tui = start_themed("", library());
    let id = id_of(&play_e1(&mut tui));
    tui.send(samples(id, same(0.0)));
    assert_eq!(columns(&tui, 19, 3, 78), "⠤".repeat(76));
    let buffer = tui.buffer();
    for x in 2..78 {
        assert_eq!(buffer[(x, 18)].fg, MAGENTA, "column {}", x + 1);
    }
}

#[test]
fn fr_10_wave_has_the_accent_color_in_dark_and_light() {
    for (config, color) in [
        ("theme = \"dark\"", Color::Cyan),
        ("theme = \"light\"", Color::Blue),
    ] {
        let mut tui = start_themed(config, library());
        let id = id_of(&play_e1(&mut tui));
        tui.send(samples(id, same(0.0)));
        assert_eq!(tui.row(19), wave_line(&"⠤".repeat(76)), "{config}");
        let buffer = tui.buffer();
        for x in 2..78 {
            assert_eq!(buffer[(x, 18)].fg, color, "{config}: column {}", x + 1);
        }
    }
}

// The sound meter, the charts and the keys

/// The top border of the player panel, 80 cells wide, with `meter` at columns 62 to 77.
fn player_top(meter: &str) -> String {
    format!("╭ Player {} {meter} ─╮", "─".repeat(51))
}

#[test]
fn ac_12_meter_is_on_the_top_border_on_row_16() {
    let (mut tui, id) = playing();
    tui.send(sound(id, LEVELS, same(0.0)));
    assert_eq!(tui.row(16), player_top(METER));
    assert_eq!(columns(&tui, 16, 62, 77), METER);
    assert_eq!(tui.row(19), wave_line(&"⠤".repeat(76)));
}

/// A row of the Downloads tab: `label` from column 3, `middle` from column 12 and `right` ending
/// at column 78.
fn chart_row(label: &str, middle: &str, right: &str) -> String {
    let left = format!("{label}{}{middle}", " ".repeat(9 - cells(label)));
    let gap = " ".repeat(76 - cells(&left) - cells(right));
    format!("│ {left}{gap}{right} │")
}

#[test]
fn ac_13_downloads_tab_charts_stay_above_the_content_border() {
    let (mut tui, _) = playing();
    tui.send(key('4'));
    let rows = tui.rows();
    let storage = "▰".repeat(9) + &"▱".repeat(31) + "  1200 MB / 5000 MB";
    let mut expected = vec![panel_top("Downloads", 80), list_row("E1", "✓ 1200 MB")];
    expected.extend((4..=12).map(|_| panel_row("", 80)));
    expected.push(chart_row("Speed", "", "0 KB/s"));
    expected.push(chart_row("Storage", &storage, ""));
    expected.push(bottom_border());
    assert_eq!(rows[1..15], expected);
    assert_eq!(tui.row(12), panel_row("", 80));
    assert!(tui.row(13).starts_with("│ Speed"), "{}", tui.row(13));
    assert!(tui.row(14).starts_with("│ Storage"), "{}", tui.row(14));
    assert_eq!(tui.row(16), panel_top("Player", 80));
}

/// `Alpha` with `E1` to `E40`, newest first; `E17` is downloaded.
fn forty_episodes() -> Library {
    let date = |day: usize| match day {
        1..=30 => format!("2026-11-{day:02}"),
        _ => format!("2026-12-{:02}", day - 30),
    };
    let mut episodes: Vec<_> = (1..=40)
        .map(|n| episode(&format!("E{n}"), &date(41 - n)))
        .collect();
    episodes[16].state = downloaded("e17.mp3", 1_000_000);
    Library {
        podcasts: vec![podcast(ALPHA, "Alpha", episodes)],
        ..Library::default()
    }
}

/// The title of the selected row, which must be the only one.
#[track_caller]
fn selected_title(tui: &Tui) -> (u16, String) {
    let [row] = tui.selected_rows()[..] else {
        panic!("not one selected row: {:?}", tui.selected_rows());
    };
    let text = tui.row(usize::from(row));
    let title = text[4..].split_whitespace().next().unwrap().to_owned();
    (row, title)
}

#[test]
fn ac_14_selected_item_stays_visible_and_page_keys_follow_the_list() {
    let mut tui = start("", forty_episodes());
    tui.send(ENTER);
    for _ in 1..17 {
        tui.send(key('j'));
    }
    assert_eq!(selected_title(&tui).1, "E17");
    play_selected(&mut tui);
    let (row, title) = selected_title(&tui);
    assert_eq!(title, "E17");
    assert!((3..=14).contains(&row), "row {row}");
    assert_eq!(tui.row(15), bottom_border());
    // 12 episode rows, 3 to 14.
    tui.send(press(KeyCode::PageDown));
    assert_eq!(selected_title(&tui).1, "E29");
    tui.send(press(KeyCode::PageUp));
    assert_eq!(selected_title(&tui).1, "E17");
}

#[test]
fn ac_15_click_on_the_progress_bar_seeks_on_row_22() {
    let (mut tui, id) = playing();
    tui.send(Event::Playback(PlaybackEvent::Progress {
        id,
        seeks: 0,
        position: 0,
        length: Some(2700),
    }));
    let column = tui.find(22, &format!("{}  0:00 / 45:00", "─".repeat(20)));
    let actions = tui.click(column + 5, 22);
    assert_eq!(actions, [Action::Playback(PlaybackCommand::Seek(675))]);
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

/// The samples of each sound report among `events`.
fn waves(events: &[Event]) -> Vec<Vec<f32>> {
    let waves = events.iter().filter_map(|event| match event {
        Event::Playback(PlaybackEvent::SoundLevels { wave, .. }) => Some(wave.clone()),
        _ => None,
    });
    waves.collect()
}

/// Writes 1 second of a mono 16-bit WAV file at 48 kHz that rises from -0.9 to 0.9 in 8000
/// samples, again and again. Sound reports come every 4000 samples, so the last 1024 samples of
/// each one rise all the way.
fn write_ramp(path: &Path) {
    let rate = 48_000_u32;
    let mut data = Vec::new();
    for i in 0..rate {
        let sample = -0.9 + 1.8 * (i % 8000) as f32 / 8000.0;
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

/// The waves that the real player sends for the ramp with `volume` and `muted`.
fn ramp_waves(dir: &Path, volume: u8, muted: bool) -> Vec<Vec<f32>> {
    let mut library = library_with("e1.wav", 96_044);
    library.player = PlayerSettings {
        volume,
        muted,
        ..PlayerSettings::default()
    };
    let mut tui = start("", library);
    let command = play_e1(&mut tui);
    waves(&play_for(dir, command, 0.5))
}

#[test]
fn ac_9_player_sends_1024_samples_newest_last() {
    let dir = TempDir::new("player_wave_ac_9");
    write_ramp(&dir.0.join("e1.wav"));
    let waves = ramp_waves(&dir.0, 100, false);
    assert!(!waves.is_empty(), "no sound reports");
    for (n, wave) in waves.iter().enumerate() {
        assert_eq!(wave.len(), 1024, "report {n}");
        for (i, pair) in wave.windows(2).enumerate() {
            assert!(pair[0] < pair[1], "report {n}, sample {i}: {pair:?}");
        }
        assert!(wave.iter().all(|s| (-1.0..=1.0).contains(s)), "report {n}");
    }
}

#[test]
fn ac_9_samples_do_not_change_with_the_volume() {
    let dir = TempDir::new("player_wave_ac_9_volume");
    write_ramp(&dir.0.join("e1.wav"));
    let full = ramp_waves(&dir.0, 100, false);
    assert!(!full.is_empty(), "no sound reports");
    assert!(full.iter().all(|wave| wave.len() == 1024));
    for (volume, muted) in [(30, false), (0, false), (100, true)] {
        assert_eq!(ramp_waves(&dir.0, volume, muted), full, "{volume} {muted}");
    }
}

/// The directory of the 2 seconds of a 440 Hz tone that `audio-playback` uses.
fn audio_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/audio")
}

#[test]
fn ac_10_samples_reach_the_app_10_times_per_second() {
    let mut tui = start("", library_with("tone.mp3", 8385));
    let command = play_e1(&mut tui);
    let id = id_of(&command);

    let events = play_for(&audio_dir(), command, 1.0);

    let count = events
        .iter()
        .filter(|event| {
            matches!(event, Event::Playback(PlaybackEvent::SoundLevels { id: of, wave, .. }) if *of == id && wave.len() == 1024)
        })
        .count();
    assert!(count >= 10, "{count} reports with 1024 samples");
    for event in events {
        assert_eq!(tui.send(event), []);
    }
    let drawn = (17..=21).any(|row| wave_row(&tui, row) != spaces());
    assert!(drawn, "{:#?}", tui.rows());
}
