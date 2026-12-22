//! Playing files on an output, as the app wants it.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;

use super::meter::Meter;
use super::{
    AudioOutput, AudioSource, Frame, PlayError, PlaybackCommand, PlaybackEvent, SAMPLE_RATE, lock,
};

/// How much the volume changes per frame at most: from silence to all in 10 ms. A sudden change
/// would click.
const FADE: f32 = 100.0 / SAMPLE_RATE as f32;

/// Gets the events of the player, also on the thread of the output.
type Report = Arc<dyn Fn(PlaybackEvent) + Send + Sync>;

/// Plays one file at a time on an [`AudioOutput`].
///
/// It measures time by the samples that the output takes, never by a clock, and sends
/// [`PlaybackEvent::Progress`] at least once per second of sound.
pub struct AudioPlayer {
    media_dir: PathBuf,
    output: Box<dyn AudioOutput>,
    report: Report,
    playback: Option<Arc<Mutex<Playback>>>,
    /// Whether the last [`AudioPlayer::check_output`] found that the file has ended.
    ending: bool,
}

impl AudioPlayer {
    /// Creates a player without a loaded file. It does not use `output` before the first file.
    ///
    /// `media_dir` is the directory of the files, and `report` gets the events. It is also called
    /// on the thread of the output, so it must not block.
    pub fn new(
        media_dir: PathBuf,
        output: Box<dyn AudioOutput>,
        report: impl Fn(PlaybackEvent) + Send + Sync + 'static,
    ) -> Self {
        Self {
            media_dir,
            output,
            report: Arc::new(report),
            playback: None,
            ending: false,
        }
    }

    /// Does `command` before it returns. Opening a file or device takes time, so call it outside
    /// the UI thread.
    ///
    /// A file that cannot be opened is reported before the output is started.
    pub fn handle(&mut self, command: PlaybackCommand) {
        let (id, result) = match command {
            PlaybackCommand::Play {
                id,
                file,
                position,
                speed,
                volume,
            } => (id, self.play(id, &file, position, speed, volume)),
            PlaybackCommand::Stop => return self.unload(),
            command => {
                let Some(playback) = &self.playback else {
                    return;
                };
                let mut playback = lock(playback);
                (playback.id, playback.change(command))
            }
        };
        if let Err(error) = result {
            self.fail(id, error);
        }
    }

    /// Reports when the output has failed, and stops it some time after the end of a file.
    ///
    /// Call it regularly while there are no commands, with enough time in between for the output
    /// to play what it has already taken.
    pub(crate) fn check_output(&mut self) {
        let Some(playback) = &self.playback else {
            return;
        };
        let (id, ended) = {
            let playback = lock(playback);
            (playback.id, playback.ended)
        };
        if !ended {
            if let Some(error) = self.output.failure() {
                self.fail(id, error);
            }
        } else if self.ending {
            self.unload();
        } else {
            self.ending = true;
        }
    }

    fn play(
        &mut self,
        id: u64,
        file: &str,
        position: u64,
        speed: u8,
        volume: u8,
    ) -> Result<(), PlayError> {
        self.unload();
        let mut source = AudioSource::open(&self.media_dir.join(file), speed)?;
        if position > 0 {
            source.seek(Duration::from_secs(position))?;
        }
        let playback = Arc::new(Mutex::new(Playback {
            id,
            source,
            seeks: 0,
            volume,
            paused: false,
            gain: 0.0,
            reported: None,
            unreported_frames: 0,
            ended: false,
            meter: Meter::new(),
            report: self.report.clone(),
        }));
        self.playback = Some(playback.clone());
        let mut right = None;
        let samples = std::iter::from_fn(move || {
            right.take().or_else(|| {
                let frame = lock(&playback).next_frame()?;
                right = Some(frame[1]);
                Some(frame[0])
            })
        });
        self.output.start(Box::new(samples))
    }

    /// Stops the output and forgets the file, if there is one.
    fn unload(&mut self) {
        self.ending = false;
        if self.playback.take().is_some() {
            self.output.stop();
        }
    }

    fn fail(&mut self, id: u64, error: PlayError) {
        self.unload();
        (self.report)(PlaybackEvent::Failed { id, error });
    }
}

/// The file that is loaded. The player changes it while the output takes samples from it.
struct Playback {
    id: u64,
    source: AudioSource,
    seeks: u64,
    volume: u8,
    paused: bool,
    /// The factor for the samples. It moves to the one of `volume`, or to 0 while it is paused.
    gain: f32,
    /// The position in the last progress event of this place in the file.
    reported: Option<u64>,
    unreported_frames: u32,
    /// Whether the end or a failure was reported.
    ended: bool,
    /// Analyzes the sound after the speed change and before the volume (charts FR-2).
    meter: Meter,
    report: Report,
}

impl Playback {
    /// Does a command for a loaded file. After the end there is none.
    fn change(&mut self, command: PlaybackCommand) -> Result<(), PlayError> {
        if self.ended {
            return Ok(());
        }
        match command {
            PlaybackCommand::Pause => self.paused = true,
            PlaybackCommand::Resume => self.paused = false,
            PlaybackCommand::SetSpeed(speed) => self.source.set_speed(speed),
            PlaybackCommand::SetVolume(volume) => self.volume = volume,
            PlaybackCommand::Seek(position) => {
                self.seeks += 1;
                self.reported = None;
                self.source.seek(Duration::from_secs(position))?;
            }
            // The player does these itself.
            PlaybackCommand::Play { .. } | PlaybackCommand::Stop => {}
        }
        Ok(())
    }

    /// Returns the next frame for the output, or `None` after the end of the file.
    fn next_frame(&mut self) -> Option<Frame> {
        let target = if self.paused {
            0.0
        } else {
            f32::from(self.volume) / 100.0
        };
        self.gain = target.clamp(self.gain - FADE, self.gain + FADE);
        self.report_progress();
        if self.paused && self.gain == 0.0 && !self.source.ended() {
            return Some(Frame::default());
        }
        let frame = self.source.next().zip(self.source.next());
        if frame.is_none() {
            self.report_end();
        }
        self.unreported_frames += 1;
        let (left, right) = frame?;
        if let Some(levels) = self.meter.push(f32::midpoint(left, right)) {
            let id = self.id;
            (self.report)(PlaybackEvent::SoundLevels {
                id,
                levels,
                wave: self.meter.wave(),
            });
        }
        Some([left * self.gain, right * self.gain])
    }

    /// Reports each new second of the file, and at 0.5x also the same one again.
    fn report_progress(&mut self) {
        let position = self.source.position().as_secs();
        if self.reported == Some(position) && self.unreported_frames < SAMPLE_RATE {
            return;
        }
        self.reported = Some(position);
        self.unreported_frames = 0;
        (self.report)(PlaybackEvent::Progress {
            id: self.id,
            seeks: self.seeks,
            position,
            length: self.source.length().map(|length| length.as_secs()),
        });
    }

    fn report_end(&mut self) {
        if !self.ended {
            self.ended = true;
            let id = self.id;
            let event = if self.source.failed() {
                let error = PlayError::UnsupportedFormat;
                PlaybackEvent::Failed { id, error }
            } else {
                let time = Utc::now();
                PlaybackEvent::Ended { id, time }
            };
            (self.report)(event);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::mpsc::{Receiver, channel};

    use super::super::Samples;
    use super::*;

    /// What the player has told the output, which fails with `failure`.
    #[derive(Default)]
    struct Device {
        samples: Option<Samples>,
        stops: usize,
        failure: Option<PlayError>,
    }

    struct FakeOutput(Arc<Mutex<Device>>);

    impl AudioOutput for FakeOutput {
        fn start(&mut self, samples: Samples) -> Result<(), PlayError> {
            self.0.lock().unwrap().samples = Some(samples);
            Ok(())
        }

        fn stop(&mut self) {
            self.0.lock().unwrap().stops += 1;
        }

        fn failure(&mut self) -> Option<PlayError> {
            self.0.lock().unwrap().failure.take()
        }
    }

    /// A player that has started to play 2 seconds of sound as playback 1.
    fn playing() -> (AudioPlayer, Arc<Mutex<Device>>, Receiver<PlaybackEvent>) {
        let device = Arc::new(Mutex::new(Device::default()));
        let (sender, events) = channel();
        let media = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/audio");
        let output = Box::new(FakeOutput(device.clone()));
        let mut player = AudioPlayer::new(media, output, move |event| {
            let _ = sender.send(event);
        });
        player.handle(PlaybackCommand::Play {
            id: 1,
            file: "tone.mp3".to_owned(),
            position: 0,
            speed: 10,
            volume: 100,
        });
        (player, device, events)
    }

    #[test]
    fn fr_13_device_that_fails_while_playing_is_reported_once() {
        let (mut player, device, events) = playing();
        player.check_output();
        assert_eq!(events.try_iter().count(), 0);

        device.lock().unwrap().failure = Some(PlayError::DeviceStopped);
        player.check_output();
        player.check_output();

        let mut events = events.try_iter();
        assert!(matches!(
            events.next(),
            Some(PlaybackEvent::Failed {
                id: 1,
                error: PlayError::DeviceStopped
            })
        ));
        assert!(events.next().is_none());
        assert_eq!(device.lock().unwrap().stops, 1);
    }

    /// The device still has to play what it has taken.
    #[test]
    fn output_is_stopped_at_the_second_check_after_the_end() {
        let (mut player, device, _events) = playing();
        let samples = device.lock().unwrap().samples.take();
        samples.unwrap().for_each(drop);
        player.check_output();
        assert_eq!(device.lock().unwrap().stops, 0);
        player.check_output();
        player.check_output();
        assert_eq!(device.lock().unwrap().stops, 1);
    }
}
