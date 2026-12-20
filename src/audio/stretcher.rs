//! Changing the speed of sound without its pitch.

use std::collections::VecDeque;

use timestretch::{
    Parameters, PreparedSession, ProcessStatus, SessionConfig, SessionError, SessionResult,
    StreamSession, TempoRate,
};

use super::input::Input;
use super::{CHANNELS, Frame, SAMPLE_RATE};

/// How much of the full volume comes back per frame after a loud moment: all of it in a second.
const RECOVERY: f32 = 1.0 / SAMPLE_RATE as f32;

/// Takes frames from an [`Input`] and gives fewer or more of them, at another speed.
pub(super) struct Stretcher {
    session: StreamSession,
    /// The frames that the session has got and not played yet, the next one first.
    unplayed: VecDeque<Frame>,
    /// The frames that were removed from the start of `unplayed`.
    removed: u64,
    gain: f32,
}

impl Stretcher {
    /// Creates a stretcher for `speed`, in tenths.
    ///
    /// # Errors
    /// Returns an error only for a speed that the library does not support.
    pub(super) fn new(speed: u8) -> SessionResult<Self> {
        let session = PreparedSession::new(SessionConfig {
            source_sample_rate: SAMPLE_RATE,
            output_sample_rate: SAMPLE_RATE,
            channels: CHANNELS.into(),
            parameters: Parameters::keylock(TempoRate::new(f64::from(speed) / 10.0)?),
            ..SessionConfig::default()
        })?;
        Ok(Self {
            session: session.activate(),
            unplayed: VecDeque::new(),
            removed: 0,
            gain: 1.0,
        })
    }

    /// The place of the last frame in the frames that were taken, counted from the first one.
    pub(super) fn position(&self) -> f64 {
        self.session.position()
    }

    /// The frames that were taken from the input and not played.
    pub(super) fn into_unplayed(self) -> VecDeque<Frame> {
        self.unplayed
    }

    /// Returns the next frame, or `None` after the end of `input`.
    ///
    /// # Errors
    /// Returns the error of the library, which does not recover from it.
    pub(super) fn next_frame(&mut self, input: &mut Input) -> SessionResult<Option<Frame>> {
        loop {
            if let Some(frame) = self.take_output()? {
                return Ok(Some(self.limit(frame)));
            }
            match self.session.advance(1).status {
                ProcessStatus::NeedSource => self.supply(input)?,
                ProcessStatus::Finished => return Ok(None),
                ProcessStatus::Fault => {
                    return Err(self.session.fault().unwrap_or(SessionError::InvalidState));
                }
                _ => {}
            }
        }
    }

    /// Returns the next frame if the session has one ready.
    fn take_output(&mut self) -> SessionResult<Option<Frame>> {
        let mut frame = Frame::default();
        let stamp = self.session.read_output(&mut frame)?;
        if stamp.frames == 0 {
            return Ok(None);
        }
        self.session.acknowledge(stamp.consumed(stamp.frames)?)?;
        self.forget_played();
        Ok(Some(frame))
    }

    fn supply(&mut self, input: &mut Input) -> SessionResult<()> {
        let request = self
            .session
            .source_request()
            .ok_or(SessionError::InvalidState)?;
        let mut frames = Vec::with_capacity(request.frames);
        while frames.len() < request.frames
            && let Some(frame) = input.next_frame()
        {
            frames.push(frame);
        }
        if frames.is_empty() {
            return self.session.finish_input();
        }
        self.session.supply(request, frames.as_flattened())?;
        self.unplayed.extend(frames);
        Ok(())
    }

    fn forget_played(&mut self) {
        while self.removed < self.position() as u64 && self.unplayed.pop_front().is_some() {
            self.removed += 1;
        }
    }

    /// Stretched sound can be louder than the original, so this makes it quieter where it would
    /// exceed 1.0. Slow recovery keeps the form of the waves.
    fn limit(&mut self, frame: Frame) -> Frame {
        let peak = frame[0].abs().max(frame[1].abs());
        self.gain = (self.gain + RECOVERY).min(1.0).min(1.0 / peak);
        frame.map(|sample| sample * self.gain)
    }
}
