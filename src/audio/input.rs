//! Decoding a file to frames of one format.

use std::collections::VecDeque;
use std::fs::File;
use std::io;
use std::path::Path;
use std::time::Duration;

use rodio::decoder::DecoderError;
use rodio::{Decoder, Source};

use super::converter::Converter;
use super::mp4::has_possible_tables;
use super::{Frame, PlayError, root_message};
use crate::panics::contain;

/// How many frames of the file are decoded at once, at most.
const BLOCK_SIZE: usize = 1024;

/// The frames of a file at 1.0x, with [`SAMPLE_RATE`](super::SAMPLE_RATE).
pub(super) struct Input {
    /// `None` after the decoder has panicked.
    decoder: Option<Decoder<File>>,
    length: Option<Duration>,
    converter: Converter,
    /// The frame that was decoded after a change of the sample rate.
    next_decoded: Option<Frame>,
    /// The next frames to return.
    ready: VecDeque<Frame>,
    /// Whether the file has no more frames than those in `ready`.
    all_read: bool,
}

impl Input {
    /// Opens the file at `path`.
    ///
    /// # Errors
    /// Returns why it cannot be played.
    pub(super) fn open(path: &Path) -> Result<Self, PlayError> {
        let mut file = File::open(path).map_err(open_error)?;
        let size = file.metadata().map_err(open_error)?.len();
        if !has_possible_tables(&mut file, size).map_err(open_error)? {
            return Err(PlayError::UnsupportedFormat);
        }
        let decoder = Decoder::builder().with_data(file).with_byte_len(size);
        let (decoder, length, rate) = contain(|| {
            let decoder = decoder.build().map_err(decoder_error)?;
            let (length, rate) = (decoder.total_duration(), decoder.sample_rate().get());
            Ok((decoder, length, rate))
        })
        .unwrap_or(Err(PlayError::UnsupportedFormat))?;
        let mut input = Self {
            decoder: Some(decoder),
            length,
            converter: Converter::new(rate).ok_or(PlayError::UnsupportedFormat)?,
            next_decoded: None,
            ready: VecDeque::new(),
            all_read: false,
        };
        input.check()?;
        Ok(input)
    }

    /// The length of the file, or `None` when it is unknown.
    pub(super) fn length(&self) -> Option<Duration> {
        self.length
    }

    /// Whether no frames follow. It is only up to date after opening and after a seek.
    pub(super) fn ended(&self) -> bool {
        self.ready.is_empty() && self.all_read
    }

    /// Whether the file cannot be decoded any further.
    pub(super) fn failed(&self) -> bool {
        self.decoder.is_none()
    }

    /// Goes to `position`. At or after the end of the file, no frames follow.
    ///
    /// # Errors
    /// Returns why that is not possible.
    pub(super) fn seek(&mut self, position: Duration) -> Result<(), PlayError> {
        self.ready.clear();
        self.next_decoded = None;
        self.converter.reset();
        self.all_read = false;
        let Some(decoder) = &mut self.decoder else {
            return Err(PlayError::UnsupportedFormat);
        };
        match contain(|| decoder.try_seek(position)) {
            Some(Ok(())) => {}
            Some(Err(error)) => {
                let error = root_message(&error);
                // The length is unknown or wrong, for example in a file that is cut off. The errors
                // of the library have no public type that tells this.
                if !error.contains("end of stream") && !error.contains("out-of-range") {
                    return Err(PlayError::Other(error));
                }
                self.all_read = true;
            }
            None => self.give_up(),
        }
        self.check()
    }

    /// Decodes the first frames, and returns an error if that fails.
    fn check(&mut self) -> Result<(), PlayError> {
        self.fill();
        if self.failed() {
            return Err(PlayError::UnsupportedFormat);
        }
        Ok(())
    }

    /// Returns `frames` again, before those that follow.
    pub(super) fn give_back(&mut self, mut frames: VecDeque<Frame>) {
        frames.append(&mut self.ready);
        self.ready = frames;
    }

    /// Returns the next frame, or `None` at the end.
    pub(super) fn next_frame(&mut self) -> Option<Frame> {
        if self.ready.is_empty() {
            self.fill();
        }
        self.ready.pop_front()
    }

    /// Decodes until there are ready frames or the file has ended.
    fn fill(&mut self) {
        while self.ready.is_empty() && !self.all_read {
            if contain(|| self.read_block()).flatten().is_none() {
                self.give_up();
            }
        }
    }

    /// Drops the decoder, which is in an unknown state or gives sound that cannot be converted.
    fn give_up(&mut self) {
        self.decoder = None;
        self.all_read = true;
    }

    /// Decodes and converts the next block. Returns `None` when the format is not supported.
    fn read_block(&mut self) -> Option<()> {
        let decoder = self.decoder.as_mut()?;
        let mut frames: Vec<Frame> = self.next_decoded.take().into_iter().collect();
        while frames.len() < BLOCK_SIZE {
            let Some(frame) = read_frame(decoder) else {
                self.all_read = true;
                break;
            };
            // It can change with every packet.
            let rate = decoder.sample_rate().get();
            if rate != self.converter.rate() {
                self.ready.extend(self.converter.convert(&frames));
                self.ready.extend(self.converter.finish());
                self.converter = Converter::new(rate)?;
                self.next_decoded = Some(frame);
                return Some(());
            }
            frames.push(frame);
        }
        self.ready.extend(self.converter.convert(&frames));
        if self.all_read {
            self.ready.extend(self.converter.finish());
        }
        Some(())
    }
}

fn open_error(error: io::Error) -> PlayError {
    match error.kind() {
        io::ErrorKind::NotFound => PlayError::FileNotFound,
        _ => PlayError::Other(error.to_string()),
    }
}

fn decoder_error(error: DecoderError) -> PlayError {
    match error {
        DecoderError::UnrecognizedFormat | DecoderError::NoStreams => PlayError::UnsupportedFormat,
        DecoderError::IoError(message) => PlayError::Other(message),
        error => PlayError::Other(error.to_string()),
    }
}

/// Decodes the next frame, whatever number of channels it has.
fn read_frame(decoder: &mut Decoder<File>) -> Option<Frame> {
    let first = sanitize(decoder.next()?);
    // Only now, because the number can change with every packet.
    let channels = decoder.channels().get();
    if channels == 1 {
        return Some([first; 2]);
    }
    let second = sanitize(decoder.next()?);
    // The voices are often on the center channel, so both sides get a share of all others.
    let mut others = 0.0;
    for _ in 2..channels {
        others += sanitize(decoder.next()?);
    }
    let share = f32::from(channels - 1);
    Some([first, second].map(|sample| (sample + others) / share))
}

/// Returns a sample of a file as a number from -1.0 to 1.0, which a damaged file may not have.
fn sanitize(sample: f32) -> f32 {
    if sample.is_finite() {
        sample.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}
