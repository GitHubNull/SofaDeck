//! Dynamic de-esser softening harsh 4–8 kHz sibilant spikes.

use super::dsp::{Envelope, convolve_fir, fir_lowpass, soft_limit};

/// Absolute envelope floor for the high-band detector on the leveled signal.
const HF_FLOOR: f64 = 600.0;
/// Sibilant band must dominate the broadband envelope by this ratio to duck.
const HF_RATIO: f64 = 0.35;
const MIN_HF_GAIN: f64 = 0.40;

/// Splits the signal with a linear-phase complementary FIR at 4.2 kHz and
/// ducks only the high band while sibilance dominates, keeping the 2.8 kHz
/// presence region and the voice body untouched.
pub struct DeEsser {
    taps: Vec<f64>,
    delay: usize,
    hf_env: Envelope,
    full_env: Envelope,
    gain: Envelope,
}

impl DeEsser {
    pub fn new(sample_rate: u32) -> Self {
        let taps = fir_lowpass(sample_rate, 4_200.0, 127);
        let delay = taps.len() / 2;
        Self {
            taps,
            delay,
            hf_env: Envelope::new(sample_rate, 0.002, 0.060),
            full_env: Envelope::new(sample_rate, 0.002, 0.060),
            gain: Envelope {
                value: 1.0,
                ..Envelope::new(sample_rate, 0.002, 0.090)
            },
        }
    }

    pub fn process(&mut self, samples: &mut [i16]) {
        self.process_impl(samples, None);
    }

    /// Like [`Self::process`], also returning the high-band gain trajectory
    /// (used by offline tuning probes).
    #[doc(hidden)]
    pub fn process_traced(&mut self, samples: &mut [i16]) -> Vec<f64> {
        let mut gains = Vec::with_capacity(samples.len());
        self.process_impl(samples, Some(&mut gains));
        gains
    }

    fn process_impl(&mut self, samples: &mut [i16], mut trace: Option<&mut Vec<f64>>) {
        if samples.len() < self.taps.len() * 2 {
            return;
        }
        let dry: Vec<f64> = samples.iter().map(|&s| f64::from(s)).collect();
        let low = convolve_fir(&dry, &self.taps);
        for (i, sample) in samples.iter_mut().enumerate() {
            let lo = low[i];
            let delayed = if i >= self.delay {
                dry[i - self.delay]
            } else {
                0.0
            };
            let hi = delayed - lo;
            let he = self.hf_env.step(hi.abs());
            let fe = self.full_env.step(delayed.abs());
            let target = if he > HF_FLOOR && he > HF_RATIO * fe {
                (HF_RATIO * fe / (he + 1e-9)).clamp(MIN_HF_GAIN, 1.0)
            } else {
                1.0
            };
            let gain = self.gain.step_gain(target);
            if let Some(g) = trace.as_deref_mut() {
                g.push(gain);
            }
            *sample = soft_limit(lo + gain * hi);
        }
    }
}
