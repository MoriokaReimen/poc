//! The analysis of the sound meter (charts FR-2): how loud each frequency band of the sound is.

use std::f32::consts::TAU;
use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};

use super::SAMPLE_RATE;

/// The number of bands of the sound meter.
pub(crate) const BANDS: usize = 16;
/// The lowest and the highest frequency of the bands, in Hz.
const LOWEST: f32 = 60.0;
const HIGHEST: f32 = 16_000.0;
/// The samples of one analysis in [`Meter`]: about 0.17 s, enough to tell apart the narrow bands
/// at the bottom and to keep a tone near a band edge out of the next band.
const WINDOW: usize = 8192;
/// The samples between two analyses in [`Meter`]: 12 per second.
const HOP: usize = SAMPLE_RATE as usize / 12;
/// The samples of [`Meter::wave`]; at most [`WINDOW`].
const WAVE: usize = 1024;

/// Analyzes the sound that plays, sample by sample. Only [`Meter::wave`] allocates after its creation.
pub(crate) struct Meter {
    /// The last samples, as a ring that starts at `next`.
    history: Vec<f32>,
    next: usize,
    /// The samples since the last analysis.
    since: usize,
    fft: Arc<dyn RealToComplex<f32>>,
    /// The Hann window, and the sum of its squares.
    window: Vec<f32>,
    window_power: f32,
    input: Vec<f32>,
    spectrum: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
}

impl Meter {
    /// Creates a meter for samples at [`SAMPLE_RATE`], with silence before the first one.
    pub(crate) fn new() -> Self {
        Self::with_length(WINDOW)
    }

    /// `length` must be above 0.
    fn with_length(length: usize) -> Self {
        let fft = RealFftPlanner::new().plan_fft_forward(length);
        let step = TAU / length as f32;
        let window: Vec<f32> = (0..length)
            .map(|i| 0.5 - 0.5 * (step * i as f32).cos())
            .collect();
        Self {
            history: vec![0.0; length],
            next: 0,
            since: 0,
            window_power: window.iter().map(|w| w * w).sum(),
            window,
            input: fft.make_input_vec(),
            spectrum: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
        }
    }

    /// Adds the next sample of one channel, and returns the levels of the last [`WINDOW`] samples
    /// (see [`band_levels`]) after every [`HOP`] samples.
    pub(crate) fn push(&mut self, sample: f32) -> Option<[f32; BANDS]> {
        self.history[self.next] = sample;
        self.next = (self.next + 1) % self.history.len();
        self.since += 1;
        if self.since < HOP {
            return None;
        }
        self.since = 0;
        let (newer, older) = self.history.split_at(self.next);
        let samples = older.iter().chain(newer);
        for ((input, sample), w) in self.input.iter_mut().zip(samples).zip(&self.window) {
            *input = sample * w;
        }
        Some(self.levels(SAMPLE_RATE))
    }

    /// Returns the last 1024 samples that were pushed, the newest last, with silence (0.0) before
    /// the first one (player-wave FR-6).
    pub(crate) fn wave(&self) -> Vec<f32> {
        let len = self.history.len();
        let start = self.next + len - WAVE;
        (start..start + WAVE)
            .map(|i| self.history[i % len])
            .collect()
    }

    /// The levels of the windowed samples in `input`.
    fn levels(&mut self, sample_rate: u32) -> [f32; BANDS] {
        let mut power = [0.0_f32; BANDS];
        let processed =
            self.fft
                .process_with_scratch(&mut self.input, &mut self.spectrum, &mut self.scratch);
        if processed.is_err() || self.window_power <= 0.0 {
            return [f32::NEG_INFINITY; BANDS];
        }
        let bin_width = sample_rate as f32 / self.window.len() as f32;
        let bands_per_ln = BANDS as f32 / (HIGHEST / LOWEST).ln();
        for (i, bin) in self.spectrum.iter().enumerate() {
            // Saturates: 0 Hz becomes a negative band.
            let band = ((i as f32 * bin_width / LOWEST).ln() * bands_per_ln).floor() as isize;
            if let Some(power) = usize::try_from(band).ok().and_then(|b| power.get_mut(b)) {
                *power += bin.norm_sqr();
            }
        }
        // A sine with the amplitude `a` gives `a * a / 4` times the length and the window power in
        // its bins (Parseval).
        let scale = 4.0 / (self.window_power * self.window.len() as f32);
        power.map(|power| (10.0 * (power * scale).log10()).min(0.0))
    }
}

/// Returns the level of each of the [`BANDS`] frequency bands of `samples`, in dB.
///
/// `samples` is one channel at `sample_rate` samples per second, from -1.0 to 1.0. The bands are
/// spaced evenly on a logarithmic scale from 60 Hz to 16,000 Hz, the lowest first. 0 dB is the
/// loudest possible sample: a sine with the amplitude `a` in a band gives about `20 * log10(a)` dB
/// there. A band without sound, also one above half of `sample_rate`, is below -60 dB, and may be
/// `f32::NEG_INFINITY`. No level is NaN, also not for empty or short input.
#[cfg(test)]
pub(crate) fn band_levels(samples: &[f32], sample_rate: u32) -> [f32; BANDS] {
    if samples.is_empty() {
        return [f32::NEG_INFINITY; BANDS];
    }
    let mut meter = Meter::with_length(samples.len());
    for ((input, sample), w) in meter.input.iter_mut().zip(samples).zip(&meter.window) {
        *input = sample * w;
    }
    meter.levels(sample_rate)
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use super::*;

    /// The band that holds 1,000 Hz: from 979.8 Hz to 1,389.2 Hz. Band `k` starts at
    /// `60 * (16000 / 60)^(k / 16)` Hz.
    const BAND_OF_1000_HZ: usize = 8;
    /// Enough samples for the narrow bands at the bottom.
    const LENGTH: usize = 8192;

    /// `count` samples of a sine with `frequency` and `amplitude` at `rate`.
    fn sine(frequency: f32, amplitude: f32, rate: u32, count: usize) -> Vec<f32> {
        let step = TAU * frequency / rate as f32;
        let phase = |i: usize| (i as u64 % u64::from(rate)) as f32;
        (0..count)
            .map(|i| amplitude * (step * phase(i)).sin())
            .collect()
    }

    /// `count` samples of white noise from -1.0 to 1.0, always the same.
    fn noise(count: usize) -> Vec<f32> {
        let mut state: u32 = 0x1234_5678;
        (0..count)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 8) as f32 / (1 << 23) as f32 - 1.0
            })
            .collect()
    }

    /// The step of the meter that `level` gets (FR-3): 0 for a space, 1 for `▁` up to 8 for `█`.
    fn step(level: f32) -> u32 {
        if level < -60.0 {
            0
        } else {
            (((level + 60.0) / 7.5) as u32 + 1).min(8)
        }
    }

    #[track_caller]
    fn assert_no_nan(levels: &[f32; BANDS]) {
        assert!(levels.iter().all(|level| !level.is_nan()), "{levels:?}");
    }

    /// AC-3: the band of the tone is `█`, no other one is above `▃`.
    #[test]
    fn ac_3_sine_of_1000_hz_at_minus_6_db_fills_only_its_band() {
        let levels = band_levels(&sine(1000.0, 0.5, 48_000, LENGTH), 48_000);
        let steps = levels.map(step);
        assert_eq!(steps[BAND_OF_1000_HZ], 8, "{levels:?}");
        for (band, step) in steps.into_iter().enumerate() {
            if band != BAND_OF_1000_HZ {
                assert!(step <= 3, "band {band}: {levels:?}");
            }
        }
    }

    /// 0 dB is the loudest possible sample, so a sine at -6 dB is at about -6 dB.
    #[test]
    fn fr_3_level_of_a_sine_is_its_amplitude_in_db() {
        let levels = band_levels(&sine(1000.0, 0.5, 48_000, LENGTH), 48_000);
        let level = levels[BAND_OF_1000_HZ];
        assert!((-7.5..=0.0).contains(&level), "{levels:?}");
        let quiet = band_levels(&sine(1000.0, 0.05, 48_000, LENGTH), 48_000);
        // 20 dB less.
        let quiet = quiet[BAND_OF_1000_HZ];
        assert!((level - quiet - 20.0).abs() < 1.5, "{level} and {quiet}");
    }

    #[test]
    fn fr_2_tones_land_in_the_band_that_holds_them() {
        // 440 Hz is in band 5 (343.8 to 487.4 Hz), 3,000 Hz in band 11 (2,792.6 to 3,959.4 Hz),
        // 10,000 Hz in band 14 (7,959.3 to 11,284.9 Hz).
        for (frequency, band) in [(440.0, 5), (1000.0, 8), (3000.0, 11), (10_000.0, 14)] {
            let levels = band_levels(&sine(frequency, 0.5, 48_000, LENGTH), 48_000);
            let loudest = (0..BANDS).max_by(|&a, &b| levels[a].total_cmp(&levels[b]));
            assert_eq!(loudest, Some(band), "{frequency} Hz: {levels:?}");
            assert_eq!(step(levels[band]), 8, "{frequency} Hz: {levels:?}");
        }
    }

    /// The decoder may give other rates than the one of the player.
    #[test]
    fn fr_2_other_sample_rates_put_a_tone_in_the_same_band() {
        for rate in [8_000, 11_025, 22_050, 44_100, 96_000] {
            // The same time span, so the same frequency resolution, as `LENGTH` at 48 kHz.
            let count = LENGTH * rate as usize / 48_000;
            let levels = band_levels(&sine(1000.0, 0.5, rate, count), rate);
            assert_eq!(step(levels[BAND_OF_1000_HZ]), 8, "{rate} Hz: {levels:?}");
            let others = (0..BANDS).filter(|&band| band != BAND_OF_1000_HZ);
            for band in others {
                assert!(
                    step(levels[band]) <= 3,
                    "{rate} Hz, band {band}: {levels:?}"
                );
            }
        }
    }

    /// At 8 kHz nothing is above 4,000 Hz, so bands 13 to 15 (from 5,613.7 Hz on) show a space,
    /// even for the loudest noise. Band 12 (3,959.4 to 5,613.7 Hz) is partly below 4,000 Hz.
    #[test]
    fn fr_2_bands_above_half_the_sample_rate_are_silent() {
        let levels = band_levels(&noise(LENGTH * 8_000 / 48_000), 8_000);
        assert_no_nan(&levels);
        for band in 13..BANDS {
            assert!(levels[band] < -60.0, "band {band}: {levels:?}");
        }
        for band in 0..12 {
            assert!(levels[band] >= -60.0, "band {band}: {levels:?}");
        }
    }

    #[test]
    fn fr_3_silence_is_below_minus_60_db_in_every_band() {
        for count in [LENGTH, 4800, 1] {
            let levels = band_levels(&vec![0.0; count], 48_000);
            assert!(levels.iter().all(|&l| l < -60.0), "{count}: {levels:?}");
        }
    }

    #[test]
    fn empty_input_is_silence() {
        for rate in [48_000, 8_000, 1] {
            let levels = band_levels(&[], rate);
            assert!(levels.iter().all(|&l| l < -60.0), "{rate}: {levels:?}");
        }
    }

    /// White noise at full scale spreads over every band, and no band is above 0 dB.
    #[test]
    fn fr_3_full_scale_noise_is_in_every_band_and_never_above_0_db() {
        let levels = band_levels(&noise(LENGTH), 48_000);
        for (band, level) in levels.into_iter().enumerate() {
            assert!((-60.0..=0.0).contains(&level), "band {band}: {levels:?}");
        }
    }

    /// The player may hand over fewer samples than a full window, at any length.
    #[test]
    fn short_buffers_give_levels_without_nan_and_never_above_0_db() {
        for count in [1, 2, 3, 100, 1023, 4095, 4800] {
            let levels = band_levels(&sine(1000.0, 0.5, 48_000, count), 48_000);
            assert_no_nan(&levels);
            assert!(levels.iter().all(|&l| l <= 0.0), "{count}: {levels:?}");
        }
    }

    /// A meter after `count` pushes of 0.0, 1.0, 2.0 and so on.
    fn pushed(count: usize) -> Meter {
        let mut meter = Meter::new();
        for i in 0..count {
            meter.push(i as f32);
        }
        meter
    }

    fn numbers(range: std::ops::Range<usize>) -> Vec<f32> {
        range.map(|i| i as f32).collect()
    }

    #[test]
    fn player_wave_fr_6_new_meter_has_1024_samples_of_silence() {
        assert_eq!(Meter::new().wave(), vec![0.0; 1024]);
    }

    #[test]
    fn player_wave_fr_6_few_samples_come_last_after_silence() {
        let wave = pushed(3).wave();
        assert_eq!(wave.len(), 1024);
        assert_eq!(wave[..1021], vec![0.0; 1021]);
        assert_eq!(wave[1021..], [0.0, 1.0, 2.0]);
    }

    #[test]
    fn player_wave_fr_6_wave_is_the_last_1024_samples_newest_last() {
        for count in [1024, 1025, 2000, 4000, 4001] {
            assert_eq!(
                pushed(count).wave(),
                numbers(count - 1024..count),
                "{count}"
            );
        }
    }

    /// The history is a ring of 8192 samples.
    #[test]
    fn player_wave_fr_6_wave_follows_the_ring_around() {
        for count in [
            8191,
            8192,
            8193,
            8192 + 1023,
            8192 + 1024,
            10_000,
            3 * 8192 + 5,
        ] {
            assert_eq!(
                pushed(count).wave(),
                numbers(count - 1024..count),
                "{count}"
            );
        }
    }

    /// The wave does not change the levels or when they come.
    #[test]
    fn player_wave_fr_8_levels_come_as_before() {
        let mut meter = Meter::new();
        let reports = (0..HOP * 3).filter(|_| meter.push(0.0).is_some()).count();
        assert_eq!(reports, 3);
        assert_eq!(meter.wave(), vec![0.0; 1024]);
    }

    #[test]
    fn longer_buffers_than_usual_work_too() {
        let levels = band_levels(&sine(1000.0, 0.5, 48_000, 48_000), 48_000);
        assert_eq!(step(levels[BAND_OF_1000_HZ]), 8, "{levels:?}");
    }
}
