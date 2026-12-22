//! An audio file at a chosen speed.

use std::path::Path;
use std::time::Duration;

use timestretch::TransitionEnvelope;

use super::input::Input;
use super::stretcher::Stretcher;
use super::{CHANNELS, Frame, PlayError, SAMPLE_RATE};

/// The speed at which the samples of the file are played as they are.
const NORMAL_SPEED: u8 = 10;

/// A decoded audio file at a chosen speed, as samples from -1.0 to 1.0.
///
/// The iterator gives [`CHANNELS`] samples for each of the [`SAMPLE_RATE`] moments of a second,
/// and `None` at the end of the file. A file that is cut off ends where its data ends.
pub struct AudioSource {
    input: Input,
    length: Option<Duration>,
    speed: u8,
    /// `None` at [`NORMAL_SPEED`].
    stretcher: Option<Stretcher>,
    /// The place in the file where `played_frames` and the `stretcher` began.
    start: Duration,
    /// The frames that were played without a stretcher since `start`.
    played_frames: u64,
    ended: bool,
    last_frame: Frame,
    /// Hides the step in the sound after a seek or a change of the speed.
    transition: TransitionEnvelope,
    /// The second sample of the frame that the iterator has begun.
    right: Option<f32>,
}

impl AudioSource {
    /// Opens the file at `path`, to play it from its start. Its content decides the format.
    ///
    /// `speed` is in tenths, from 5 to 20. It does not change the pitch.
    ///
    /// # Errors
    /// Returns why the file cannot be played.
    pub fn open(path: &Path, speed: u8) -> Result<Self, PlayError> {
        let input = Input::open(path)?;
        let mut source = Self {
            length: input.length(),
            input,
            speed: NORMAL_SPEED,
            stretcher: None,
            start: Duration::ZERO,
            played_frames: 0,
            ended: false,
            last_frame: Frame::default(),
            transition: TransitionEnvelope::default(),
            right: None,
        };
        source.set_speed(speed);
        Ok(source)
    }

    /// The length of the file at 1.0x, or `None` when it is unknown.
    pub fn length(&self) -> Option<Duration> {
        self.length
    }

    /// The place in the file of the sample that was returned last, whatever the speed is.
    pub fn position(&self) -> Duration {
        let frames = match &self.stretcher {
            Some(stretcher) => stretcher.position(),
            None => self.played_frames as f64,
        };
        self.start + Duration::from_secs_f64(frames / f64::from(SAMPLE_RATE))
    }

    /// Whether no samples follow.
    pub(super) fn ended(&self) -> bool {
        self.ended
    }

    /// Whether the file has ended because the rest of it cannot be decoded.
    pub(super) fn failed(&self) -> bool {
        self.ended && self.input.failed()
    }

    /// Goes to `position` in the file. At or after its end, no samples follow.
    ///
    /// # Errors
    /// Returns the message of the audio library when the file cannot be searched.
    pub fn seek(&mut self, position: Duration) -> Result<(), PlayError> {
        // The library gives an error for a position after the end of some formats.
        let past_end = self.length.filter(|length| position >= *length);
        self.ended = past_end.is_some();
        if !self.ended {
            self.input.seek(position)?;
            self.ended = self.input.ended();
        }
        self.restart(past_end.unwrap_or(position));
        Ok(())
    }

    /// Changes the speed, in tenths from 5 to 20, for the samples from now on.
    pub fn set_speed(&mut self, speed: u8) {
        if speed == self.speed {
            return;
        }
        self.speed = speed;
        // Not `self.position()`, which is the one of `Iterator` here.
        let position = Self::position(self);
        if let Some(stretcher) = self.stretcher.take() {
            self.input.give_back(stretcher.into_unplayed());
        }
        self.restart(position);
    }

    /// Plays on from `input`, which is at `position`.
    fn restart(&mut self, position: Duration) {
        self.start = position;
        self.played_frames = 0;
        // It accepts every speed that is allowed here. Without one, the file plays at 1.0x.
        self.stretcher = (self.speed != NORMAL_SPEED)
            .then(|| Stretcher::new(self.speed).ok())
            .flatten();
        self.transition.begin(self.last_frame);
    }

    fn next_frame(&mut self) -> Option<Frame> {
        if self.ended {
            return None;
        }
        let stretched = self
            .stretcher
            .as_mut()
            .map(|s| s.next_frame(&mut self.input));
        let frame = match stretched {
            Some(Ok(frame)) => frame,
            Some(Err(_)) => {
                // Sound at the wrong speed is better than none.
                self.set_speed(NORMAL_SPEED);
                self.input.next_frame()
            }
            None => self.input.next_frame(),
        };
        let Some(mut frame) = frame else {
            self.ended = true;
            return None;
        };
        self.played_frames += 1;
        self.transition.apply(&mut frame, CHANNELS.into());
        self.last_frame = frame;
        Some(frame)
    }
}

impl Iterator for AudioSource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if let Some(right) = self.right.take() {
            return Some(right);
        }
        let [left, right] = self.next_frame()?;
        self.right = Some(right);
        Some(left)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The stretcher refuses a sample that is not a number. The decoder never gives one, so the test
    /// puts it into the input.
    #[test]
    fn fr_6_file_plays_on_at_normal_speed_when_the_stretcher_fails() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/audio/tone.mp3");
        let mut source = AudioSource::open(Path::new(path), 20).unwrap();
        source.input.give_back([[f32::NAN; 2]].into());

        let samples = source.by_ref().count();

        assert_eq!(source.speed, NORMAL_SPEED);
        assert!(source.ended() && !source.failed());
        // At 2.0x, the 2 seconds of the file would take 1 second.
        let seconds = samples as f64 / f64::from(SAMPLE_RATE * u32::from(CHANNELS));
        assert!((1.8..2.2).contains(&seconds), "{seconds}");
    }
}
