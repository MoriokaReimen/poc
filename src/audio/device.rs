//! The audio device of the computer.

use std::error::Error;
use std::num::NonZero;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use std::vec;

use rodio::cpal::traits::HostTrait;
use rodio::cpal::{self, ErrorKind};
use rodio::{
    ChannelCount, Device, DeviceSinkBuilder, DeviceSinkError, MixerDeviceSink, SampleRate, Source,
};

use super::{AudioOutput, CHANNELS, PlayError, SAMPLE_RATE, Samples, lock};

/// The samples in a block: 10 ms of sound.
const BLOCK_SIZE: usize = SAMPLE_RATE as usize / 100 * CHANNELS as usize;
/// How many blocks wait for the device: 200 ms, so that slow decoding does not interrupt the sound.
const BLOCKS: usize = 20;
/// How long a device may take no samples until it counts as failed. PipeWire reports no error when
/// it ends.
const STALL_LIMIT: Duration = Duration::from_secs(5);

/// Plays on the default device of the system, which is open only between start and stop.
pub(crate) struct DeviceOutput {
    sink: Option<MixerDeviceSink>,
    /// Why the device has stopped. Each start has its own.
    failure: Arc<Mutex<Option<PlayError>>>,
    /// When the device took samples for the last time.
    last_taken: Arc<Mutex<Instant>>,
}

impl Default for DeviceOutput {
    fn default() -> Self {
        Self {
            sink: None,
            failure: Arc::default(),
            last_taken: Arc::new(Mutex::new(Instant::now())),
        }
    }
}

impl AudioOutput for DeviceOutput {
    fn start(&mut self, mut samples: Samples) -> Result<(), PlayError> {
        self.stop();
        self.failure = Arc::default();
        let sink = open_device(self.failure.clone())?;
        self.last_taken = Arc::new(Mutex::new(Instant::now()));
        let (sender, blocks) = sync_channel(BLOCKS);
        sink.mixer().add(BlockSource {
            blocks,
            last_taken: self.last_taken.clone(),
            block: Vec::new().into_iter(),
        });
        self.sink = Some(sink);
        // Decoding in the thread of the device could stall the sound. This thread ends after the
        // last sample, or when stopping drops the receiver.
        thread::spawn(move || {
            loop {
                let block: Vec<f32> = samples.by_ref().take(BLOCK_SIZE).collect();
                if block.is_empty() || sender.send(block).is_err() {
                    return;
                }
            }
        });
        Ok(())
    }

    fn stop(&mut self) {
        self.sink = None;
    }

    fn failure(&mut self) -> Option<PlayError> {
        let failure = lock(&self.failure).take();
        let stalled = lock(&self.last_taken).elapsed() > STALL_LIMIT;
        failure.or_else(|| stalled.then_some(PlayError::DeviceStopped))
    }
}

/// Opens the default device. A later error that ends the sound is stored in `failure`.
fn open_device(failure: Arc<Mutex<Option<PlayError>>>) -> Result<MixerDeviceSink, PlayError> {
    let device = default_device()?;
    let on_error = move |error: cpal::Error| {
        if ends_sound(error.kind()) {
            lock(&failure).get_or_insert_with(|| device_error(&error, PlayError::DeviceStopped));
        }
    };
    let mut sink = DeviceSinkBuilder::from_device(device)
        .map(|builder| {
            builder
                .with_channels(CHANNEL_COUNT)
                .with_sample_rate(RATE)
                .with_error_callback(on_error)
        })
        .and_then(|builder| builder.open_sink_or_fallback())
        .map_err(|error| open_error(&error))?;
    sink.log_on_drop(false);
    Ok(sink)
}

fn open_error(error: &DeviceSinkError) -> PlayError {
    let cause = error.source().and_then(|cause| cause.downcast_ref());
    match cause {
        Some(cause) => device_error(cause, PlayError::NoDevice),
        None => PlayError::Other(error.to_string()),
    }
}

/// Returns the reason of `error`, which is `missing` when there is no such device.
fn device_error(error: &cpal::Error, missing: PlayError) -> PlayError {
    match error.kind() {
        ErrorKind::DeviceNotAvailable | ErrorKind::HostUnavailable => missing,
        _ => PlayError::Other(error.to_string()),
    }
}

fn default_device() -> Result<Device, PlayError> {
    // `default_host` panics when the audio system is not available.
    let host = cpal::available_hosts().into_iter().next();
    let host = host.ok_or(PlayError::NoDevice)?;
    let host =
        cpal::host_from_id(host).map_err(|error| device_error(&error, PlayError::NoDevice))?;
    host.default_output_device().ok_or(PlayError::NoDevice)
}

/// Whether the device stops after an error of this kind.
fn ends_sound(kind: ErrorKind) -> bool {
    !matches!(
        kind,
        ErrorKind::Xrun | ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied
    )
}

// The compiler evaluates these, and both numbers are constants that are not 0.
const CHANNEL_COUNT: ChannelCount = NonZero::new(CHANNELS).unwrap();
const RATE: SampleRate = NonZero::new(SAMPLE_RATE).unwrap();

/// Gives the blocks of the decoding thread to the device. It never waits, and is silent while
/// there is no block.
struct BlockSource {
    blocks: Receiver<Vec<f32>>,
    last_taken: Arc<Mutex<Instant>>,
    block: vec::IntoIter<f32>,
}

impl Iterator for BlockSource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if let Some(sample) = self.block.next() {
            return Some(sample);
        }
        *lock(&self.last_taken) = Instant::now();
        self.block = match self.blocks.try_recv() {
            Ok(block) => block,
            // A whole frame, so that left and right stay in place.
            Err(TryRecvError::Empty) => vec![0.0; CHANNELS.into()],
            Err(TryRecvError::Disconnected) => return None,
        }
        .into_iter();
        self.block.next()
    }
}

impl Source for BlockSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        CHANNEL_COUNT
    }

    fn sample_rate(&self) -> SampleRate {
        RATE
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fr_13_missing_device_has_a_reason_of_its_own() {
        for (kind, expected) in [
            (ErrorKind::DeviceNotAvailable, PlayError::NoDevice),
            (ErrorKind::HostUnavailable, PlayError::NoDevice),
            (ErrorKind::BackendError, PlayError::Other("x".to_owned())),
        ] {
            let error = cpal::Error::with_message(kind, "x");
            assert_eq!(device_error(&error, PlayError::NoDevice), expected);
        }
    }

    #[test]
    fn device_gets_silence_in_whole_frames_until_the_next_block() {
        let (sender, blocks) = sync_channel(BLOCKS);
        let mut source = BlockSource {
            blocks,
            last_taken: Arc::new(Mutex::new(Instant::now())),
            block: Vec::new().into_iter(),
        };
        assert_eq!(source.next(), Some(0.0));
        sender.send(vec![0.1, 0.2]).unwrap();
        let samples: Vec<f32> = source.by_ref().take(3).collect();
        assert_eq!(samples, [0.0, 0.1, 0.2]);
        drop(sender);
        assert_eq!(source.next(), None);
    }
}
