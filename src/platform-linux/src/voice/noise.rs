//! Stationary noise suppression via STFT Wiener-style gain with a per-bin
//! noise profile estimated from the quietest frames of the capture.

const FRAME: usize = 512;
const HOP: usize = 128;
const BINS: usize = FRAME / 2 + 1;
/// Per-bin noise magnitude percentile across all frames (stationary estimate).
const NOISE_PERCENTILE: usize = 15;
const OVER_SUBTRACT: f64 = 2.6;
const GAIN_FLOOR: f64 = 0.10;

/// Estimates a stationary noise profile (LF hum/rumble plus broadband hiss
/// pumped by the remote's AGC) and attenuates each bin toward it, leaving
/// bins dominated by speech untouched. Gain is smoothed across frames
/// (instant down, slow up) to avoid musical-noise artifacts.
pub struct NoiseSuppressor {
    window: Vec<f64>,
}

impl Default for NoiseSuppressor {
    fn default() -> Self {
        Self::new()
    }
}

impl NoiseSuppressor {
    pub fn new() -> Self {
        let window = (0..FRAME)
            .map(|i| {
                0.5 * (1.0 - (2.0 * std::f64::consts::PI * i as f64 / (FRAME - 1) as f64).cos())
            })
            .collect();
        Self { window }
    }

    pub fn process(&mut self, samples: &mut [i16], _sample_rate: u32) {
        if samples.len() < FRAME * 2 {
            return;
        }
        // Zero-pad so every real sample is covered by full window overlap;
        // per-sample normalization is then a constant and never explodes.
        let pad = FRAME - HOP;
        let total = samples.len() + 2 * pad;
        let mut padded = vec![0.0f64; total];
        for (i, &s) in samples.iter().enumerate() {
            padded[pad + i] = f64::from(s);
        }
        let n_frames = (total - FRAME) / HOP + 1;
        let mut mags = vec![0.0f64; n_frames * BINS];
        let mut re = vec![0.0f64; FRAME];
        let mut im = vec![0.0f64; FRAME];
        for frame in 0..n_frames {
            let start = frame * HOP;
            for (k, &w) in self.window.iter().enumerate() {
                re[k] = padded[start + k] * w;
                im[k] = 0.0;
            }
            fft(&mut re, &mut im, false);
            let row = &mut mags[frame * BINS..(frame + 1) * BINS];
            for (bin, m) in row.iter_mut().enumerate() {
                *m = re[bin].hypot(im[bin]);
            }
        }

        let mut noise = vec![0.0f64; BINS];
        for bin in 0..BINS {
            let mut col: Vec<f64> = (0..n_frames).map(|f| mags[f * BINS + bin]).collect();
            col.sort_by(f64::total_cmp);
            noise[bin] = col[col.len() * NOISE_PERCENTILE / 100].max(1e-6);
        }

        let mut out = vec![0.0f64; total];
        let mut norm = vec![0.0f64; total];
        let mut prev_gain = vec![1.0f64; BINS];
        for frame in 0..n_frames {
            let start = frame * HOP;
            for (k, &w) in self.window.iter().enumerate() {
                re[k] = padded[start + k] * w;
                im[k] = 0.0;
            }
            fft(&mut re, &mut im, false);
            for bin in 0..BINS {
                let mag = re[bin].hypot(im[bin]);
                let ratio = OVER_SUBTRACT * noise[bin] / mag.max(1e-6);
                let target = (1.0 - ratio * ratio).clamp(GAIN_FLOOR, 1.0).sqrt();
                // Instant attack when more suppression is needed, 0.6 release.
                let smoothed = if target < prev_gain[bin] {
                    target
                } else {
                    0.6 * prev_gain[bin] + 0.4 * target
                };
                prev_gain[bin] = smoothed;
                re[bin] *= smoothed;
                im[bin] *= smoothed;
                if bin > 0 && bin < BINS - 1 {
                    re[FRAME - bin] *= smoothed;
                    im[FRAME - bin] *= smoothed;
                }
            }
            fft(&mut re, &mut im, true);
            for (k, &w) in self.window.iter().enumerate() {
                out[start + k] += re[k] * w;
                norm[start + k] += w * w;
            }
        }
        for (i, sample) in samples.iter_mut().enumerate() {
            let scale = out[pad + i] / norm[pad + i];
            *sample = scale
                .round()
                .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
        }
    }
}

/// In-place iterative radix-2 FFT (`inverse = false` for forward).
fn fft(re: &mut [f64], im: &mut [f64], inverse: bool) {
    let n = re.len();
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if j > i {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = if inverse {
            2.0 * std::f64::consts::PI / len as f64
        } else {
            -2.0 * std::f64::consts::PI / len as f64
        };
        let w_re = angle.cos();
        let w_im = angle.sin();
        for chunk in 0..n / len {
            let base = chunk * len;
            let (mut cur_re, mut cur_im) = (1.0f64, 0.0f64);
            for k in 0..len / 2 {
                let (a, b) = (base + k, base + k + len / 2);
                let t_re = re[b] * cur_re - im[b] * cur_im;
                let t_im = re[b] * cur_im + im[b] * cur_re;
                re[b] = re[a] - t_re;
                im[b] = im[a] - t_im;
                re[a] += t_re;
                im[a] += t_im;
                let next_re = cur_re * w_re - cur_im * w_im;
                cur_im = cur_re * w_im + cur_im * w_re;
                cur_re = next_re;
            }
        }
        len *= 2;
    }
    if inverse {
        let scale = 1.0 / n as f64;
        for k in 0..n {
            re[k] *= scale;
            im[k] *= scale;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fft;

    #[test]
    fn fft_roundtrip_preserves_signal() {
        let n = 512;
        let mut re: Vec<f64> = (0..n)
            .map(|i| (2.0 * std::f64::consts::PI * 7.0 * i as f64 / n as f64).sin())
            .collect();
        let mut im = vec![0.0; n];
        let original = re.clone();
        fft(&mut re, &mut im, false);
        // Bin 7 should carry the full energy of the sine.
        let bin7 = re[7].hypot(im[7]);
        assert!((bin7 - 256.0).abs() < 1.0, "bin7 magnitude: {bin7}");
        fft(&mut re, &mut im, true);
        for (a, b) in re.iter().zip(&original) {
            assert!((a - b).abs() < 1e-9);
        }
    }
}
