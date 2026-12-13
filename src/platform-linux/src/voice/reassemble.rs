//! Stream reassembly of ATVV audio frames from arbitrarily fragmented BLE notifications.
//!
//! A single 134-byte audio frame typically arrives as 6×20B + 14B GATT
//! notifications, and notifications may also be coalesced or preceded by stray
//! bytes. [`FrameReassembler`] buffers incoming chunks, validates frame headers,
//! and drops one byte at a time to resynchronize when garbage is encountered.

use std::collections::VecDeque;

use super::adpcm::{DEFAULT_FRAME_LEN, MAX_FRAME_LEN, MIN_FRAME_LEN, is_valid_frame_header};

/// Maximum number of frames worth of bytes retained in the reassembly buffer.
pub const BUFFER_FRAME_MULTIPLIER: usize = 4;

/// Validates a `Caps.frame_len` value, falling back to [`DEFAULT_FRAME_LEN`]
/// when it is below 7 bytes or above 1024 bytes.
pub fn sanitize_frame_len(frame_len: usize) -> usize {
    if (MIN_FRAME_LEN..=MAX_FRAME_LEN).contains(&frame_len) {
        frame_len
    } else {
        tracing::warn!(
            frame_len,
            "invalid ATVV audio frame_len; falling back to {DEFAULT_FRAME_LEN}"
        );
        DEFAULT_FRAME_LEN
    }
}

/// Byte-stream reassembler with header validation and bounded memory.
#[derive(Debug)]
pub struct FrameReassembler {
    buf: VecDeque<u8>,
    frame_len: usize,
    max_buffer_len: usize,
    dropped_bytes: u64,
}

impl Default for FrameReassembler {
    fn default() -> Self {
        Self::new(DEFAULT_FRAME_LEN)
    }
}

impl FrameReassembler {
    pub fn new(frame_len: usize) -> Self {
        let frame_len = sanitize_frame_len(frame_len);
        Self {
            buf: VecDeque::new(),
            frame_len,
            max_buffer_len: frame_len * BUFFER_FRAME_MULTIPLIER,
            dropped_bytes: 0,
        }
    }

    pub fn frame_len(&self) -> usize {
        self.frame_len
    }

    pub fn max_buffer_len(&self) -> usize {
        self.max_buffer_len
    }

    pub fn buffered_len(&self) -> usize {
        self.buf.len()
    }

    /// Total bytes discarded either while resynchronizing or enforcing the cap.
    pub fn dropped_bytes(&self) -> u64 {
        self.dropped_bytes
    }

    /// Updates the frame length. If the effective length changes, any partial
    /// buffered fragment from the old framing is discarded.
    pub fn set_frame_len(&mut self, frame_len: usize) {
        let frame_len = sanitize_frame_len(frame_len);
        if frame_len != self.frame_len {
            self.clear();
            self.frame_len = frame_len;
            self.max_buffer_len = frame_len * BUFFER_FRAME_MULTIPLIER;
        }
    }

    pub fn clear(&mut self) {
        self.buf.clear();
    }

    /// Appends raw notification bytes and enforces the buffer cap without
    /// extracting frames (for pull-based [`Self::next_frame`] consumers).
    pub fn extend(&mut self, data: &[u8]) {
        self.buf.extend(data.iter().copied());
        self.enforce_cap();
    }

    /// Appends raw notification bytes and extracts every complete valid frame.
    pub fn push(&mut self, data: &[u8]) -> Vec<Vec<u8>> {
        self.buf.extend(data.iter().copied());
        let mut frames = Vec::new();
        while let Some(frame) = self.next_frame() {
            frames.push(frame);
        }
        self.enforce_cap();
        frames
    }

    /// Extracts the next valid frame, discarding leading garbage bytes until a
    /// valid header is found or fewer than `frame_len` bytes remain.
    pub fn next_frame(&mut self) -> Option<Vec<u8>> {
        while self.buf.len() >= self.frame_len {
            let header = [
                self.buf[0],
                self.buf[1],
                self.buf[2],
                self.buf[3],
                self.buf[4],
                self.buf[5],
            ];
            if is_valid_frame_header(&header) {
                let frame: Vec<u8> = self.buf.drain(..self.frame_len).collect();
                return Some(frame);
            }
            self.buf.pop_front();
            self.dropped_bytes += 1;
        }
        self.enforce_cap();
        None
    }

    fn enforce_cap(&mut self) {
        if self.buf.len() > self.max_buffer_len {
            let excess = self.buf.len() - self.max_buffer_len;
            self.buf.drain(..excess);
            self.dropped_bytes += excess as u64;
        }
    }
}
