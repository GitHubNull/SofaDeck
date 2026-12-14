//! Streaming linear PCM resampler for ATVV (8/16 kHz) to fixed-rate sinks.
//!
//! Keeps only the last input sample between `push` calls so adjacent packets
//! interpolate seamlessly without clicks at chunk boundaries.

#[derive(Debug, Clone)]
pub struct LinearResampler {
    from_rate: u32,
    to_rate: u32,
    out_index: u64,
    total_in: u64,
    prev_sample: Option<i16>,
}

impl LinearResampler {
    pub fn new(from_rate: u32, to_rate: u32) -> Self {
        Self {
            from_rate: from_rate.max(1),
            to_rate: to_rate.max(1),
            out_index: 0,
            total_in: 0,
            prev_sample: None,
        }
    }

    pub fn from_rate(&self) -> u32 {
        self.from_rate
    }

    pub fn to_rate(&self) -> u32 {
        self.to_rate
    }

    pub fn reset(&mut self) {
        self.out_index = 0;
        self.total_in = 0;
        self.prev_sample = None;
    }

    pub fn push(&mut self, input: &[i16], out: &mut Vec<i16>) {
        if input.is_empty() {
            return;
        }
        if self.from_rate == self.to_rate {
            out.extend_from_slice(input);
            self.total_in += input.len() as u64;
            self.prev_sample = input.last().copied();
            return;
        }
        let from = u64::from(self.from_rate);
        let to = u64::from(self.to_rate);
        let base = self.total_in;
        let sample_at = |idx: u64| -> i16 {
            if idx + 1 == base {
                self.prev_sample.unwrap_or(0)
            } else {
                input[(idx - base) as usize]
            }
        };
        self.total_in += input.len() as u64;
        let end = self.total_in;
        while (self.out_index * from) / to + 1 < end {
            let pos = self.out_index * from;
            let idx = pos / to;
            let frac = pos % to;
            let s0 = i64::from(sample_at(idx));
            let s1 = i64::from(sample_at(idx + 1));
            let interpolated = (s0 * (to - frac) as i64 + s1 * frac as i64) / to as i64;
            out.push(interpolated.clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16);
            self.out_index += 1;
        }
        self.prev_sample = input.last().copied();
    }

    /// Emits the final held sample so the tail of the stream is not dropped.
    pub fn flush(&mut self, out: &mut Vec<i16>) {
        if self.from_rate != self.to_rate
            && let Some(last) = self.prev_sample.take()
            && self.out_index * u64::from(self.from_rate)
                <= self.total_in.saturating_sub(1) * u64::from(self.to_rate)
        {
            out.push(last);
            self.out_index += 1;
        }
    }
}

pub fn resample_to_16k(samples: &[i16], sample_rate: u32) -> Vec<i16> {
    if sample_rate == 16_000 {
        return samples.to_vec();
    }
    let mut resampler = LinearResampler::new(sample_rate, 16_000);
    let mut out = Vec::with_capacity(samples.len() * 2 + 2);
    resampler.push(samples, &mut out);
    resampler.flush(&mut out);
    out
}
