//! Audio: decoding a file, changing its speed without its pitch, and playing it.
//!
//! [`AudioSource`] makes samples without a device, and [`AudioPlayer`] gives them to an
//! [`AudioOutput`]. So everything but the device itself works in tests.

mod converter;
mod device;
mod input;
mod meter;
mod mp4;
mod player;
mod source;
mod stretcher;

use std::error::Error;
use std::sync::{Mutex, MutexGuard, PoisonError};

use chrono::{DateTime, Utc};

pub(crate) use device::DeviceOutput;
pub use player::AudioPlayer;
pub use source::AudioSource;

/// The samples per second and channel of an [`AudioSource`], whatever the file has.
pub const SAMPLE_RATE: u32 = 48_000;
/// The channels of an [`AudioSource`], whatever the file has.
pub const CHANNELS: u16 = 2;

/// A sample for the left and one for the right ear.
type Frame = [f32; CHANNELS as usize];

/// Why a file cannot be played.
#[derive(Clone, Debug, PartialEq)]
pub enum PlayError {
    /// The content is in no format that POC can decode. An empty file is one of these.
    UnsupportedFormat,
    /// There is no such file.
    FileNotFound,
    /// There is no audio device.
    NoDevice,
    /// The audio device has stopped while it was playing.
    DeviceStopped,
    /// The message of the audio library or the system.
    Other(String),
}

/// What the app wants the player to do. A command without a loaded file is ignored, except
/// [`PlaybackCommand::Play`].
#[derive(Clone, Debug, PartialEq)]
pub enum PlaybackCommand {
    /// Play a file, instead of the one that is loaded. Answered with any number of
    /// [`PlaybackEvent::Progress`], and at the end with one [`PlaybackEvent::Ended`] or
    /// [`PlaybackEvent::Failed`], unless another `Play` or [`PlaybackCommand::Stop`] comes first.
    Play {
        /// Names this playback in the events. It is never used again, also not for the same file.
        id: u64,
        /// The name of the file in the media directory.
        file: String,
        /// Where to start, in seconds of the file. At or after its end, the playback ends at once.
        position: u64,
        /// The speed in tenths, from 5 (0.5x) to 20 (2.0x).
        speed: u8,
        /// The volume in percent, from 0 to 100.
        volume: u8,
    },
    /// Pause until [`PlaybackCommand::Resume`].
    Pause,
    /// Go on after [`PlaybackCommand::Pause`].
    Resume,
    /// Go to this second of the file, and stay paused if it is paused. At or after the end of the
    /// file the playback ends, also while it is paused.
    Seek(u64),
    /// Change the speed, in tenths as in [`PlaybackCommand::Play`].
    SetSpeed(u8),
    /// Change the volume, in percent as in [`PlaybackCommand::Play`].
    SetVolume(u8),
    /// Unload the file. No event of this playback follows.
    Stop,
}

/// What the player reports about a [`PlaybackCommand::Play`].
#[derive(Clone, Debug, PartialEq)]
pub enum PlaybackEvent {
    /// The file of a [`PlaybackCommand::Play`] is loaded, and playing has reached this position.
    Progress {
        /// The ID of the command.
        id: u64,
        /// How many [`PlaybackCommand::Seek`]s of this playback were done before. With fewer than
        /// the app has asked for, the position is out of date.
        seeks: u64,
        /// The position in the file in seconds, rounded down.
        position: u64,
        /// The length of the file in seconds, rounded down, or `None` when it is unknown.
        length: Option<u64>,
    },
    /// A playback has reached the end of its file.
    Ended {
        /// The ID of the command.
        id: u64,
        /// When it ended.
        time: DateTime<Utc>,
    },
    /// How loud each frequency band of the sound of a [`PlaybackCommand::Play`] is right now, after
    /// the speed change and before the volume (charts FR-2). Sent at least 10 times per second of
    /// played sound.
    SoundLevels {
        /// The ID of the command.
        id: u64,
        /// The level of each of the 16 bands in dB, the lowest band first. The bands are spaced
        /// evenly on a logarithmic scale from 60 Hz to 16,000 Hz; 0 dB is the loudest possible
        /// sample, and a band without sound is below -60 dB.
        levels: [f32; 16],
        /// The last 1024 samples of the sound, the mean of both channels, the newest last, from
        /// -1.0 to 1.0 (player-wave FR-6).
        wave: Vec<f32>,
    },
    /// A file cannot be played, or not any further.
    Failed {
        /// The ID of the command.
        id: u64,
        /// The reason.
        error: PlayError,
    },
}

/// Samples to play, with [`SAMPLE_RATE`] and [`CHANNELS`].
pub type Samples = Box<dyn Iterator<Item = f32> + Send>;

/// Where the sound goes, so tests can pass in a fake instead of the audio device.
pub trait AudioOutput: Send {
    /// Plays `samples` until they end, instead of those that are playing.
    ///
    /// # Errors
    /// Returns the reason to show when there is no device or it cannot be used.
    fn start(&mut self, samples: Samples) -> Result<(), PlayError>;

    /// Stops at once and drops the samples.
    fn stop(&mut self);

    /// Returns why the samples of the last [`AudioOutput::start`] do not play any more although
    /// nobody stopped them, such as a device that was unplugged.
    fn failure(&mut self) -> Option<PlayError> {
        None
    }
}

/// The message of the first cause of `error`. The errors of the audio library only say what failed.
fn root_message(error: &dyn Error) -> String {
    let mut cause = error;
    while let Some(next) = cause.source() {
        cause = next;
    }
    cause.to_string()
}

/// Locks `mutex`, also after a panic. Only decoding can panic without ending the program, and that
/// panic is caught before it reaches a lock.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
