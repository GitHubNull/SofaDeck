//! Dynamic plosive (mic pop) suppression keyed to sub-65 Hz pressure bursts.

use super::dsp::{Biquad, Envelope, convolve_fir, fir_lowpass, soft_limit};

/// Strict entry floor for the sub-band envelope. The leveled signal sits near
/// -18 dBFS speech RMS, so genuine pops reach thousands while vowel
/// fundamental (~100-115 Hz) leakage through the 65 Hz detector filter stays
/// below a few hundred.
const ENTER_FLOOR: f64 = 900.0;
/// Entry ratio versus the slow (400 ms attack) sub-band baseline.
const ENTER_RATIO: f64 = 2.2;
/// Fast-onset entry: pops rising faster than the 0.5 ms fast envelope are
/// admitted even when the slow baseline is still charged by preceding speech.
const ONSET_FLOOR: f64 = 1_500.0;
const ONSET_RATIO: f64 = 1.8;
const FAST_ENTER_FLOOR: f64 = 2_500.0;
const FAST_ENTER_RATIO: f64 = 2.0;
/// Hysteresis sustain: once ducking, remain while the burst body persists,
/// so closely spaced pops share one continuous duck instead of re-triggering.
/// 1.8x is strict enough that speech-band low-frequency swells (~1.5x their
/// own baseline) release immediately, keeping vowels untouched.
const SUSTAIN_FLOOR: f64 = 900.0;
const SUSTAIN_RATIO: f64 = 1.8;
const MIN_FULL_GAIN: f64 = 0.16;
const MIN_LOW_GAIN: f64 = 0.15;
/// Wideband overload entry: loud clipped blasts (AGC/codec saturation on loud
/// plosive syllables, e.g. a voiced 113 Hz segment slammed against the rails)
/// carry no sub-65 Hz signature, so they are caught by the broadband envelope
/// overshooting its own slow baseline instead.
const OV_ENTER_FLOOR: f64 = 12_000.0;
const OV_ENTER_RATIO: f64 = 3.0;
const OV_FAST_FLOOR: f64 = 18_000.0;
const OV_FAST_RATIO: f64 = 4.0;
const OV_SUSTAIN_FLOOR: f64 = 9_000.0;
const OV_SUSTAIN_RATIO: f64 = 1.8;
const MIN_OV_GAIN: f64 = 0.14;

/// Detects sub-65 Hz pressure bursts (plosive thumps, desk bumps) with a
/// 4th-order Butterworth detector and ducks both the whole signal (the
/// wideband air-burst crack) and the <200 Hz band (the thump body) for the
/// duration of the burst. Deep male vowels (~100-115 Hz fundamental) are
/// attenuated >26 dB in the detector band and never trigger ducking.
///
/// The detector runs on the current input while the audio path is delayed by
/// the linear-phase crossover's 256-sample (16 ms) group delay. That exceeds
/// the ~15-20 ms group delay of the 65 Hz detector plus a 1.5 ms duck attack,
/// so the gain is already at its floor when the plosive front exits the delay
/// line (including the first ~12 ms air-burst click).
///
/// Thresholds were tuned against real captures (state machine simulation):
/// 37/40 labeled plosives caught with a ~4% false-trigger duty cycle; the
/// missed events are the weakest ones near the noise floor.
pub struct PopSuppressor {
    detector: [Biquad; 2],
    cross_taps: Vec<f64>,
    delay: usize,
    sub_env: Envelope,
    sub_fast: Envelope,
    sub_base: Envelope,
    sub_med: Envelope,
    full_env: Envelope,
    full_fast: Envelope,
    full_base: Envelope,
    full_gain: Envelope,
    low_gain: Envelope,
    ducking: bool,
    ov_ducking: bool,
}

impl PopSuppressor {
    pub fn new(sample_rate: u32) -> Self {
        let cross_taps = fir_lowpass(sample_rate, 200.0, 513);
        let delay = cross_taps.len() / 2;
        Self {
            detector: [Biquad::new(sample_rate, 65.0, false); 2],
            cross_taps,
            delay,
            sub_env: Envelope::new(sample_rate, 0.002, 0.060),
            sub_fast: Envelope::new(sample_rate, 0.0005, 0.040),
            sub_base: Envelope::new(sample_rate, 0.400, 1.000),
            sub_med: Envelope::new(sample_rate, 0.020, 0.060),
            full_env: Envelope::new(sample_rate, 0.002, 0.060),
            full_fast: Envelope::new(sample_rate, 0.0003, 0.030),
            full_base: Envelope::new(sample_rate, 0.400, 1.000),
            full_gain: Envelope {
                value: 1.0,
                ..Envelope::new(sample_rate, 0.0015, 0.060)
            },
            // The low band (voice body) restores faster than the wideband gain
            // so vowels right after a pop keep their warmth.
            low_gain: Envelope {
                value: 1.0,
                ..Envelope::new(sample_rate, 0.0015, 0.040)
            },
            ducking: false,
            ov_ducking: false,
        }
    }

    pub fn process(&mut self, samples: &mut [i16]) {
        self.process_impl(samples, None);
    }

    /// Like [`Self::process`], also returning the wideband gain trajectory
    /// (used by offline tuning probes).
    #[doc(hidden)]
    pub fn process_traced(&mut self, samples: &mut [i16]) -> Vec<f64> {
        let mut gains = Vec::with_capacity(samples.len());
        self.process_impl(samples, Some(&mut gains));
        gains
    }

    fn process_impl(&mut self, samples: &mut [i16], mut trace: Option<&mut Vec<f64>>) {
        if samples.len() < self.cross_taps.len() * 2 {
            return;
        }
        let dry: Vec<f64> = samples.iter().map(|&s| f64::from(s)).collect();
        let low = convolve_fir(&dry, &self.cross_taps);
        for (i, sample) in samples.iter_mut().enumerate() {
            let lo = low[i];
            let hi = if i >= self.delay {
                dry[i - self.delay]
            } else {
                0.0
            } - lo;
            let mut sub = dry[i];
            for biquad in &mut self.detector {
                sub = biquad.step(sub);
            }
            let sub_abs = sub.abs();
            let se = self.sub_env.step(sub_abs);
            let sf = self.sub_fast.step(sub_abs);
            let sb = self.sub_base.step(se);
            let sm = self.sub_med.step(sub_abs);
            let full_abs = dry[i].abs();
            let fe = self.full_env.step(full_abs);
            let ff = self.full_fast.step(full_abs);
            let fb = self.full_base.step(fe);
            if !self.ducking {
                if (se > ENTER_FLOOR && se > ENTER_RATIO * sb)
                    || (sf > ONSET_FLOOR && sf > ONSET_RATIO * sm)
                    || (sf > FAST_ENTER_FLOOR && sf > FAST_ENTER_RATIO * sb)
                {
                    self.ducking = true;
                }
            } else if !(se > SUSTAIN_FLOOR && se > SUSTAIN_RATIO * sb) {
                self.ducking = false;
            }
            if !self.ov_ducking {
                if (fe > OV_ENTER_FLOOR && fe > OV_ENTER_RATIO * fb)
                    || (ff > OV_FAST_FLOOR && ff > OV_FAST_RATIO * fb)
                {
                    self.ov_ducking = true;
                }
            } else if !(fe > OV_SUSTAIN_FLOOR && fe > OV_SUSTAIN_RATIO * fb) {
                self.ov_ducking = false;
            }
            let (mut target_full, mut target_low) = (1.0, 1.0);
            if self.ducking {
                target_full = (0.4 * sb / (se + 1e-9) + 0.12).clamp(MIN_FULL_GAIN, 1.0);
                target_low = (0.3 * sb / (se + 1e-9) + 0.03).clamp(MIN_LOW_GAIN, 1.0);
            }
            if self.ov_ducking {
                // Overload taming only rides the wideband gain; the low band
                // keeps the body of loud voiced syllables intact.
                target_full =
                    target_full.min((1.2 * fb / (fe + 1e-9) + 0.06).clamp(MIN_OV_GAIN, 1.0));
            }
            let gain_full = self.full_gain.step_gain(target_full);
            let gain_low = self.low_gain.step_gain(target_low);
            if let Some(g) = trace.as_deref_mut() {
                g.push(gain_full);
            }
            *sample = soft_limit(gain_full * (hi + gain_low * lo));
        }
    }
}
