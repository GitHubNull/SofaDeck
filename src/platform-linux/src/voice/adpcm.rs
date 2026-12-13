//! IMA/DVI ADPCM decoding for ATVV audio (v1.0 continuous and v0.4 framed).
//!
//! - **ATVV v1.0** streams headerless ADPCM frames whose decoder state carries
//!   over continuously across frames; it resets on `AUDIO_START (0x04)` to
//!   `(0, 0)` and resynchronizes on `AUDIO_SYNC (0x0a)`. Feed chunks through
//!   [`ImaAdpcmDecoder::decode_payload`] without resetting between frames.
//! - **ATVV v0.4** prefixes every frame with a 6-byte big-endian header and
//!   resets decoder state per frame:
//!
//! ```text
//! [0..2]  SeqID (u16 BE)
//! [2]     fixed marker 0x00
//! [3..5]  initial predictor (i16 BE)
//! [5]     initial step index (0..=88)
//! [6..]   ADPCM payload, high nibble first then low nibble (2 samples/byte)
//! ```
//!
//! v0.4 decoding emits the header predictor as the first sample, followed by
//! one sample per nibble (a default 134-byte frame yields 1 + 256 = 257 samples).

use thiserror::Error;

/// Default ATVV audio frame length in bytes (6-byte header + 128-byte payload).
pub const DEFAULT_FRAME_LEN: usize = 134;
/// Minimum accepted frame length (6-byte header + at least 1 payload byte).
pub const MIN_FRAME_LEN: usize = 7;
/// Maximum accepted frame length from `Caps`.
pub const MAX_FRAME_LEN: usize = 1024;
/// Samples produced by a default 134-byte frame (1 predictor + 256 nibbles).
pub const SAMPLES_PER_DEFAULT_FRAME: usize = 257;
/// Maximum valid IMA step index.
pub const MAX_STEP_INDEX: u8 = 88;

/// Standard IMA/DVI step-size table (indices 0..=88).
pub const IMA_STEP_TABLE: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];

/// Standard IMA/DVI step-index delta table indexed by `nibble & 0x07`.
pub const IMA_INDEX_TABLE: [i32; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum FrameError {
    #[error("audio frame too short: {0} bytes (minimum {MIN_FRAME_LEN})")]
    TooShort(usize),
    #[error("invalid audio frame marker at byte 2: {0:#04x}")]
    InvalidMarker(u8),
    #[error("invalid ADPCM step index at byte 5: {0} (max {MAX_STEP_INDEX})")]
    InvalidStepIndex(u8),
}

/// Parsed 6-byte ATVV audio frame header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameHeader {
    pub seq_id: u16,
    pub predictor: i16,
    pub step_index: u8,
}

/// A decoded audio frame together with the decoder state after its last nibble.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedFrame {
    pub header: FrameHeader,
    pub final_predictor: i16,
    pub final_step_index: u8,
    pub samples: Vec<i16>,
}

/// Validates the fixed marker and step index of a candidate frame header.
///
/// Used by the stream reassembler to distinguish frame boundaries from garbage.
pub fn is_valid_frame_header(header: &[u8]) -> bool {
    header.len() >= 6 && header[2] == 0x00 && header[5] <= MAX_STEP_INDEX
}

/// Stateful IMA/DVI 4-bit ADPCM decoder (high nibble first).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImaAdpcmDecoder {
    predictor: i16,
    step_index: u8,
}

impl ImaAdpcmDecoder {
    pub fn new(predictor: i16, step_index: u8) -> Result<Self, FrameError> {
        if step_index > MAX_STEP_INDEX {
            return Err(FrameError::InvalidStepIndex(step_index));
        }
        Ok(Self {
            predictor,
            step_index,
        })
    }

    pub fn predictor(&self) -> i16 {
        self.predictor
    }

    pub fn step_index(&self) -> u8 {
        self.step_index
    }

    /// Decodes one 4-bit nibble, updates the clamped predictor/step index, and
    /// returns the resulting PCM sample.
    pub fn decode_nibble(&mut self, nibble: u8) -> i16 {
        let step = IMA_STEP_TABLE[usize::from(self.step_index)];
        let mut diff = step >> 3;
        if nibble & 0x04 != 0 {
            diff += step;
        }
        if nibble & 0x02 != 0 {
            diff += step >> 1;
        }
        if nibble & 0x01 != 0 {
            diff += step >> 2;
        }

        let next = if nibble & 0x08 != 0 {
            i32::from(self.predictor) - diff
        } else {
            i32::from(self.predictor) + diff
        };
        self.predictor = next.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;

        let index = i32::from(self.step_index) + IMA_INDEX_TABLE[usize::from(nibble & 0x07)];
        self.step_index = index.clamp(0, i32::from(MAX_STEP_INDEX)) as u8;
        self.predictor
    }

    /// Decodes payload bytes (high nibble first, low nibble second).
    pub fn decode_payload(&mut self, payload: &[u8], out: &mut Vec<i16>) {
        out.reserve(payload.len() * 2);
        for &byte in payload {
            out.push(self.decode_nibble(byte >> 4));
            out.push(self.decode_nibble(byte & 0x0f));
        }
    }
}

/// Parses and independently decodes one complete ATVV audio frame.
///
/// The first output sample is the header predictor itself, followed by two
/// samples per payload byte.
pub fn parse_frame(frame: &[u8]) -> Result<DecodedFrame, FrameError> {
    if frame.len() < MIN_FRAME_LEN {
        return Err(FrameError::TooShort(frame.len()));
    }
    if frame[2] != 0x00 {
        return Err(FrameError::InvalidMarker(frame[2]));
    }
    let predictor = i16::from_be_bytes([frame[3], frame[4]]);
    let step_index = frame[5];
    let mut decoder = ImaAdpcmDecoder::new(predictor, step_index)?;

    let mut samples = Vec::with_capacity((frame.len() - 6) * 2 + 1);
    samples.push(predictor);
    decoder.decode_payload(&frame[6..], &mut samples);

    Ok(DecodedFrame {
        header: FrameHeader {
            seq_id: u16::from_be_bytes([frame[0], frame[1]]),
            predictor,
            step_index,
        },
        final_predictor: decoder.predictor(),
        final_step_index: decoder.step_index(),
        samples,
    })
}
