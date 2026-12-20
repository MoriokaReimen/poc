//! Converting the sample rate of a file.

use std::ops::RangeInclusive;

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};

use super::{CHANNELS, Frame, SAMPLE_RATE};

/// The sample rates that a file may have. Others are only in damaged files.
const RATES: RangeInclusive<u32> = 1_000..=768_000;
/// The frames that are converted at once, at least. More make the conversion more exact.
const CHUNK_SIZE: usize = 1024;

/// Converts frames to [`SAMPLE_RATE`], without moving them in time.
pub(super) struct Converter {
    rate: u32,
    /// `None` when the frames have the right rate.
    resampler: Option<Fft<f32>>,
    /// The frames that are too few for a chunk.
    waiting: Vec<Frame>,
    /// How many frames to drop, because the resampler starts with silence.
    delay: usize,
    taken: u64,
    given: u64,
}

impl Converter {
    /// Creates a converter for frames with `rate`, or returns `None` when that is not supported.
    pub(super) fn new(rate: u32) -> Option<Self> {
        if !RATES.contains(&rate) {
            return None;
        }
        let resampler = match rate {
            SAMPLE_RATE => None,
            _ => {
                let (from, to) = (rate as usize, SAMPLE_RATE as usize);
                let channels = CHANNELS.into();
                Some(Fft::new(from, to, CHUNK_SIZE, channels, FixedSync::Both).ok()?)
            }
        };
        let mut converter = Self {
            rate,
            resampler,
            waiting: Vec::new(),
            delay: 0,
            taken: 0,
            given: 0,
        };
        converter.reset();
        Some(converter)
    }

    /// The sample rate of the frames to convert.
    pub(super) fn rate(&self) -> u32 {
        self.rate
    }

    /// Forgets all frames, to start at another place.
    pub(super) fn reset(&mut self) {
        self.waiting.clear();
        self.taken = 0;
        self.given = 0;
        if let Some(resampler) = &mut self.resampler {
            resampler.reset();
            self.delay = resampler.output_delay();
        }
    }

    /// Converts `frames`, which follow the last ones. Some of the result may come later.
    pub(super) fn convert(&mut self, frames: &[Frame]) -> Vec<Frame> {
        let Some(resampler) = &mut self.resampler else {
            return frames.to_vec();
        };
        self.taken += frames.len() as u64;
        self.waiting.extend(frames);
        let size = resampler.input_frames_next();
        let mut converted = Vec::new();
        while self.waiting.len() >= size {
            converted.extend(convert_chunk(resampler, &self.waiting[..size]));
            self.waiting.drain(..size);
        }
        let silence = self.delay.min(converted.len());
        self.delay -= silence;
        converted.drain(..silence);
        self.given += converted.len() as u64;
        converted
    }

    /// Returns the rest of the result after the last frame.
    pub(super) fn finish(&mut self) -> Vec<Frame> {
        let Some(resampler) = &self.resampler else {
            return Vec::new();
        };
        let size = resampler.input_frames_next();
        let total = (self.taken * u64::from(SAMPLE_RATE)).div_ceil(self.rate.into());
        let missing = (total - self.given.min(total)) as usize;
        let mut rest = Vec::new();
        // The silence after the end pushes out what is still in the resampler.
        while rest.len() < missing {
            rest.extend(self.convert(&vec![Frame::default(); size]));
        }
        rest.truncate(missing);
        rest
    }
}

fn convert_chunk(resampler: &mut Fft<f32>, frames: &[Frame]) -> Vec<Frame> {
    // The buffers are made here for `channels` and their own lengths, `convert` passes exactly
    // `input_frames_next` frames, and the output has `output_frames_next`. So nothing can fail.
    const SIZES: &str = "the buffers have the sizes that the resampler asks for";
    let channels = CHANNELS.into();
    let mut output = vec![Frame::default(); resampler.output_frames_next()];
    let count = output.len();
    let input = InterleavedSlice::new(frames.as_flattened(), channels, frames.len()).expect(SIZES);
    let samples = output.as_flattened_mut();
    let mut adapter = InterleavedSlice::new_mut(samples, channels, count).expect(SIZES);
    let converted = resampler.process_into_buffer(&input, &mut adapter, None);
    converted.expect(SIZES);
    // The waves between two loud samples can be louder than both.
    for sample in samples {
        *sample = sample.clamp(-1.0, 1.0);
    }
    output
}
