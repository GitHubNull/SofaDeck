//! Speech post-processing for ATVV captures: rumble/DC removal, gentle hiss
//! smoothing, consonant presence EQ, automatic speech leveling, dynamic
//! plosive suppression, de-essing, edge fades, and a soft limiter.

/// Target active-speech RMS (~-17.9 dBFS) used for automatic makeup gain.
const TARGET_SPEECH_RMS: f64 = 4200.0;
/// Maximum automatic makeup gain (+30.1 dB) so quiet speech never becomes pure hiss.
const MAX_MAKEUP_GAIN: f64 = 32.0;
/// Soft-knee limiter threshold and headroom above it.
const LIMIT_KNEE: f64 = 22_000.0;
const LIMIT_HEADROOM: f64 = 10_000.0;
/// Raised-cosine edge fades hiding the mechanical press/release clunks that
/// land inside the capture window (the release tail drains up to 150 ms).
const FADE_IN_MS: usize = 30;
const FADE_OUT_MS: usize = 100;

/// First-order high-pass filter removing DC bias and low-frequency handling rumble.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DcHighPassFilter {
    alpha: f64,
    previous_input: f64,
    previous_output: f64,
    initialized: bool,
}

impl DcHighPassFilter {
    pub fn new(sample_rate: u32, cutoff_hz: f64) -> Self {
        let alpha = (-2.0 * std::f64::consts::PI * cutoff_hz / f64::from(sample_rate.max(1))).exp();
        Self {
            alpha,
            previous_input: 0.0,
            previous_output: 0.0,
            initialized: false,
        }
    }

    pub fn process(&mut self, samples: &mut [i16]) {
        for sample in samples {
            if !self.initialized {
                self.previous_input = f64::from(*sample);
                self.initialized = true;
            }
            let current = f64::from(*sample);
            let output = current - self.previous_input + self.alpha * self.previous_output;
            self.previous_input = current;
            self.previous_output = output;
            *sample = output
                .round()
                .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
        }
    }
}

/// RBJ peaking biquad boosting the 2–4 kHz consonant band without amplifying
/// near-Nyquist ADPCM quantization hiss.
struct PresenceFilter {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl PresenceFilter {
    fn new(sample_rate: u32, center_hz: f64, q: f64, gain_db: f64) -> Self {
        let sr = f64::from(sample_rate.max(1));
        let a = 10f64.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f64::consts::PI * center_hz.min(sr * 0.45) / sr;
        let alpha = w0.sin() / (2.0 * q);
        let a0 = 1.0 + alpha / a;
        Self {
            b0: (1.0 + alpha * a) / a0,
            b1: (-2.0 * w0.cos()) / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: (-2.0 * w0.cos()) / a0,
            a2: (1.0 - alpha / a) / a0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    fn process(&mut self, samples: &mut [i16]) {
        for sample in samples {
            let x = f64::from(*sample);
            let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
                - self.a1 * self.y1
                - self.a2 * self.y2;
            self.x2 = self.x1;
            self.x1 = x;
            self.y2 = self.y1;
            self.y1 = y;
            *sample = y.round().clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
        }
    }
}

fn frame_rms_levels(samples: &[i16], frame_len: usize) -> Vec<f64> {
    samples
        .chunks_exact(frame_len)
        .map(|frame| {
            let sum: f64 = frame.iter().map(|&s| f64::from(s).powi(2)).sum();
            (sum / frame.len() as f64).sqrt()
        })
        .collect()
}

pub(crate) fn soft_limit(sample: f64) -> i16 {
    let magnitude = sample.abs();
    let limited = if magnitude > LIMIT_KNEE {
        LIMIT_KNEE + LIMIT_HEADROOM * ((magnitude - LIMIT_KNEE) / LIMIT_HEADROOM).tanh()
    } else {
        magnitude
    };
    limited
        .round()
        .clamp(0.0, f64::from(i16::MAX))
        .copysign(sample) as i16
}

/// Full ATVV capture post-processing chain:
/// 1. 70 Hz first-order high-pass removes DC offset and slow drift.
/// 2. 4th-order 85 Hz Butterworth high-pass kills the ~58 Hz fan/hum line and
///    desk rumble measured in real captures, while the 100-115 Hz voice
///    fundamental loses <2 dB.
/// 3. Mild `[0.125, 0.75, 0.125]` low-pass tames near-Nyquist hiss (-2.5 dB @ 4 kHz).
/// 4. +3.5 dB presence bell at 2.8 kHz restores consonant articulation.
/// 5. 85th-percentile 20 ms frame RMS levels speech to `TARGET_SPEECH_RMS`
///    (capped at +30 dB), with a quadratic downward expander in inter-syllable
///    pauses and a tanh soft limiter on loud syllables.
/// 6. [`super::noise::NoiseSuppressor`] removes stationary hum/hiss per STFT bin.
/// 7. [`super::plosive::PopSuppressor`] ducks sub-65 Hz plosive bursts and
///    wideband overload blasts without touching deep-vowel fundamentals.
/// 8. [`super::deesser::DeEsser`] softens harsh 2–8 kHz sibilant spikes.
/// 9. Look-ahead [`PeakLimiter`] catches residual rail spikes.
/// 10. Raised-cosine edge fades hide press/release mechanical clunks.
pub fn postprocess(samples: &mut [i16], sample_rate: u32) {
    postprocess_impl(samples, sample_rate, None, None);
}

/// Like [`postprocess`], also returning the per-sample wideband duck gain and
/// de-esser gain trajectories (used by offline tuning probes).
#[doc(hidden)]
pub fn postprocess_traced(samples: &mut [i16], sample_rate: u32) -> (Vec<f64>, Vec<f64>) {
    let mut pop = Vec::new();
    let mut ess = Vec::new();
    postprocess_impl(samples, sample_rate, Some(&mut pop), Some(&mut ess));
    (pop, ess)
}

#[allow(clippy::too_many_lines)]
fn postprocess_impl(
    samples: &mut [i16],
    sample_rate: u32,
    pop_trace: Option<&mut Vec<f64>>,
    ess_trace: Option<&mut Vec<f64>>,
) {
    if samples.is_empty() {
        return;
    }
    DcHighPassFilter::new(sample_rate, 70.0).process(samples);
    highpass_rumble(samples, sample_rate);
    if samples.len() >= 3 {
        let original = samples.to_vec();
        for i in 1..samples.len() - 1 {
            let mixed = i32::from(original[i - 1])
                + 6 * i32::from(original[i])
                + i32::from(original[i + 1]);
            samples[i] = (mixed / 8) as i16;
        }
    }
    PresenceFilter::new(sample_rate, 2800.0, 0.9, 3.5).process(samples);
    warm_voice(samples, sample_rate);
    level_speech(samples, sample_rate);
    if std::env::var_os("SOFADEC_NS_OFF").is_none() {
        super::noise::NoiseSuppressor::new().process(samples, sample_rate);
    }
    let mut pop = super::plosive::PopSuppressor::new(sample_rate);
    match pop_trace {
        Some(trace) => {
            trace.extend(pop.process_traced(samples));
        }
        None => pop.process(samples),
    }
    let mut ess = super::deesser::DeEsser::new(sample_rate);
    match ess_trace {
        Some(trace) => {
            trace.extend(ess.process_traced(samples));
        }
        None => ess.process(samples),
    }
    PeakLimiter::new(sample_rate).process(samples);
    apply_edge_fades(samples, sample_rate);
}

/// Second pair of the 85 Hz Butterworth high-pass (rumble/hum removal).
fn highpass_rumble(samples: &mut [i16], sample_rate: u32) {
    let mut stage1 = Biquad::new(sample_rate, 85.0, true);
    let mut stage2 = Biquad::new(sample_rate, 85.0, true);
    for sample in samples.iter_mut() {
        let y = stage2.step(stage1.step(f64::from(*sample)));
        *sample = y.round().clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
    }
}

/// +2.5 dB low shelf at 220 Hz restoring the warmth the rumble filter and the
/// remote's thin MEMS response take out of the 100-300 Hz voice body.
fn warm_voice(samples: &mut [i16], sample_rate: u32) {
    let mut shelf = Biquad::low_shelf(sample_rate, 220.0, 2.5, 0.9);
    for sample in samples.iter_mut() {
        let y = shelf.step(f64::from(*sample));
        *sample = y.round().clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
    }
}

/// Hard ceiling for look-ahead peak limiting. Leveled speech legitimately
/// peaks near 24 k (high crest factor), so the ceiling sits just above it and
/// only catches outlier spikes riding at the tanh rail.
const PEAK_CEILING: f64 = 24_000.0;

/// Transparent look-ahead peak limiter: residual short spikes (codec bursts,
/// pop remnants, HF clicks) that ride above speech peaks are pulled down to
/// the ceiling with a 4 ms look-ahead and 60 ms recovery, while normal speech
/// peaks stay untouched.
pub struct PeakLimiter {
    env: Envelope,
    gain: Envelope,
    delay: usize,
}

impl PeakLimiter {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            env: Envelope::new(sample_rate, 0.001, 0.060),
            gain: Envelope {
                value: 1.0,
                ..Envelope::new(sample_rate, 0.001, 0.060)
            },
            delay: 64,
        }
    }

    pub fn process(&mut self, samples: &mut [i16]) {
        if samples.len() < self.delay * 4 {
            return;
        }
        let dry: Vec<f64> = samples.iter().map(|&s| f64::from(s)).collect();
        for (i, sample) in samples.iter_mut().enumerate() {
            let envelope = self.env.step_peak(dry[i].abs());
            let target = if envelope > PEAK_CEILING {
                PEAK_CEILING / envelope
            } else {
                1.0
            };
            let gain = self.gain.step_gain(target);
            let delayed = if i >= self.delay {
                dry[i - self.delay]
            } else {
                0.0
            };
            *sample = soft_limit(gain * delayed);
        }
    }
}

fn level_speech(samples: &mut [i16], sample_rate: u32) {
    let frame_len = (sample_rate.max(50) as usize) / 50;
    let frame_levels = frame_rms_levels(samples, frame_len);
    if frame_levels.is_empty() {
        for sample in samples {
            *sample = soft_limit(f64::from(*sample));
        }
        return;
    }
    let mut sorted_levels = frame_levels.clone();
    sorted_levels.sort_by(f64::total_cmp);
    let noise_floor = sorted_levels[sorted_levels.len() / 10].max(12.0);
    let active_level =
        sorted_levels[(sorted_levels.len() * 85) / 100].max(sorted_levels[sorted_levels.len() / 2]);
    let makeup_gain = (TARGET_SPEECH_RMS / active_level).clamp(1.0, MAX_MAKEUP_GAIN);
    // Never gate continuous speech when P10 approaches P85 (no true pauses).
    let gate_threshold = (noise_floor * 1.8).min(active_level * 0.40);

    let mut previous_gain = makeup_gain;
    let mut frames = samples.chunks_exact_mut(frame_len);
    for (frame, &rms) in frames.by_ref().zip(&frame_levels) {
        let ratio = (rms / gate_threshold).min(1.0);
        let target_gain = makeup_gain * (0.04 + 0.96 * ratio.powf(2.0));
        let smoothing = if target_gain > previous_gain {
            0.45
        } else {
            0.65
        };
        let gain = smoothing * previous_gain + (1.0 - smoothing) * target_gain;
        previous_gain = gain;
        for sample in frame {
            *sample = soft_limit(f64::from(*sample) * gain);
        }
    }
    let tail_gain = previous_gain;
    for sample in frames.into_remainder() {
        *sample = soft_limit(f64::from(*sample) * tail_gain);
    }
}

fn apply_edge_fades(samples: &mut [i16], sample_rate: u32) {
    let sr = sample_rate.max(1) as usize;
    let fade_in = sr * FADE_IN_MS / 1_000;
    let fade_out = sr * FADE_OUT_MS / 1_000;
    let n = samples.len();
    if n < fade_in + fade_out + 16 {
        return;
    }
    for (i, sample) in samples.iter_mut().enumerate().take(fade_in) {
        let gain = 0.5 * (1.0 - (std::f64::consts::PI * i as f64 / fade_in as f64).cos());
        *sample = (f64::from(*sample) * gain).round() as i16;
    }
    for (k, sample) in samples.iter_mut().skip(n - fade_out).enumerate() {
        let gain = 0.5 * (1.0 + (std::f64::consts::PI * k as f64 / fade_out as f64).cos());
        *sample = (f64::from(*sample) * gain).round() as i16;
    }
}

pub(crate) fn fir_lowpass(sample_rate: u32, cutoff_hz: f64, taps: usize) -> Vec<f64> {
    let n = if taps % 2 == 0 { taps + 1 } else { taps.max(3) };
    let sr = f64::from(sample_rate.max(1));
    let fc = cutoff_hz.clamp(10.0, sr * 0.45);
    let center = (n - 1) as f64 / 2.0;
    let norm = 2.0 * fc / sr;
    let mut coeffs: Vec<f64> = (0..n)
        .map(|i| {
            let phase = i as f64 - center;
            let x = norm * phase;
            let sinc = if phase.abs() < 1e-9 {
                norm
            } else {
                (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * phase)
            };
            let w = 2.0 * std::f64::consts::PI * i as f64 / (n - 1) as f64;
            let blackman = 0.42 - 0.5 * w.cos() + 0.08 * (2.0 * w).cos();
            sinc * blackman
        })
        .collect();
    let sum: f64 = coeffs.iter().sum();
    for c in &mut coeffs {
        *c /= sum;
    }
    coeffs
}

pub(crate) fn convolve_fir(input: &[f64], taps: &[f64]) -> Vec<f64> {
    let mut out = vec![0.0; input.len()];
    for (i, sample) in out.iter_mut().enumerate() {
        let k_max = i.min(taps.len() - 1);
        *sample = taps[..=k_max]
            .iter()
            .zip(input[i - k_max..=i].iter().rev())
            .map(|(&t, &x)| t * x)
            .sum();
    }
    out
}

/// RBJ Butterworth biquad used for side-chain detector band filtering.
#[derive(Clone, Copy)]
pub(crate) struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl Biquad {
    pub(crate) fn new(sample_rate: u32, cutoff_hz: f64, highpass: bool) -> Self {
        let sr = f64::from(sample_rate.max(1));
        let w0 = 2.0 * std::f64::consts::PI * cutoff_hz.min(sr * 0.45) / sr;
        let alpha = w0.sin() / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        let (b0, b1, b2) = if highpass {
            (
                (1.0 + w0.cos()) / 2.0 / a0,
                -(1.0 + w0.cos()) / a0,
                (1.0 + w0.cos()) / 2.0 / a0,
            )
        } else {
            (
                (1.0 - w0.cos()) / 2.0 / a0,
                (1.0 - w0.cos()) / a0,
                (1.0 - w0.cos()) / 2.0 / a0,
            )
        };
        Self {
            b0,
            b1,
            b2,
            a1: -2.0 * w0.cos() / a0,
            a2: (1.0 - alpha) / a0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    /// RBJ low shelf adding warmth back to the 100-300 Hz voice body.
    pub(crate) fn low_shelf(sample_rate: u32, cutoff_hz: f64, gain_db: f64, s: f64) -> Self {
        let sr = f64::from(sample_rate.max(1));
        let a = 10f64.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f64::consts::PI * cutoff_hz.min(sr * 0.45) / sr;
        let alpha = w0.sin() / 2.0 * ((a + 1.0 / a) * (1.0 / s - 1.0) + 2.0).sqrt();
        let two_root_a_alpha = 2.0 * a.sqrt() * alpha;
        let cos = w0.cos();
        let a0 = (a + 1.0) + (a - 1.0) * cos + two_root_a_alpha;
        Self {
            b0: a * ((a + 1.0) - (a - 1.0) * cos + two_root_a_alpha) / a0,
            b1: 2.0 * a * ((a - 1.0) - (a + 1.0) * cos) / a0,
            b2: a * ((a + 1.0) - (a - 1.0) * cos - two_root_a_alpha) / a0,
            a1: -2.0 * ((a - 1.0) + (a + 1.0) * cos) / a0,
            a2: ((a + 1.0) + (a - 1.0) * cos - two_root_a_alpha) / a0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    pub(crate) fn step(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Envelope {
    pub(crate) value: f64,
    pub(crate) attack: f64,
    pub(crate) release: f64,
}

impl Envelope {
    pub(crate) fn new(sample_rate: u32, attack_secs: f64, release_secs: f64) -> Self {
        let sr = f64::from(sample_rate.max(1));
        Self {
            value: 0.0,
            attack: (-1.0 / (attack_secs * sr)).exp(),
            release: (-1.0 / (release_secs * sr)).exp(),
        }
    }

    pub(crate) fn step(&mut self, magnitude: f64) -> f64 {
        let coeff = if magnitude > self.value {
            self.attack
        } else {
            self.release
        };
        self.value = coeff * self.value + (1.0 - coeff) * magnitude;
        self.value
    }

    /// True peak follower: instant rise, exponential decay (for limiters).
    pub(crate) fn step_peak(&mut self, magnitude: f64) -> f64 {
        self.value = magnitude.max(self.value * self.release);
        self.value
    }

    pub(crate) fn step_gain(&mut self, target: f64) -> f64 {
        let coeff = if target < self.value {
            self.attack
        } else {
            self.release
        };
        self.value = coeff * self.value + (1.0 - coeff) * target;
        self.value
    }
}
