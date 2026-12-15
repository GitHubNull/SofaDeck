//! Host-side ATVV microphone stream controller.
//!
//! Physical hold-to-talk (HTT) streams stop as soon as the remote's voice key
//! is released (`AUDIO_STOP`). A short-press tap latch must therefore ask the
//! remote to reopen the microphone (`MIC_OPEN`) so it keeps streaming in
//! software mode until the second tap or session teardown (`MIC_CLOSE`).

use std::time::{Duration, Instant};

use crate::voice::adpcm::{MAX_FRAME_LEN, MIN_FRAME_LEN};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceKeyEvent {
    Pressed,
    Released,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtvvCaps {
    pub version: u16,
    pub codecs: u16,
    pub frame_len: u16,
    pub notify_len: u16,
}

impl AtvvCaps {
    pub fn is_v10(&self) -> bool {
        self.version >= 0x0100
    }

    /// Codec identifier used in v0.4 `MIC_OPEN` (`0x02` = 16 kHz, `0x01` = 8 kHz).
    pub fn codec_id(&self) -> u8 {
        if self.codecs & 0x0002 != 0 {
            0x02
        } else {
            0x01
        }
    }
}

/// Maps a control-channel notification to a key event.
/// `0x08` = START_SEARCH (button down); `0x00` = AUDIO_STOP (button up), with
/// an optional reason byte in v1.0 (`[0x00, 0x02]` = HTT button release).
pub fn parse_ctl_event(data: &[u8]) -> Option<VoiceKeyEvent> {
    match data {
        [0x08] => Some(VoiceKeyEvent::Pressed),
        [0x00] | [0x00, 0x00 | 0x02] => Some(VoiceKeyEvent::Released),
        _ => None,
    }
}

/// Parses `AUDIO_SYNC` (`[0x0a, codec, seq(2, BE), predictor(2, BE), step_index]`).
/// Returns `(seq, predictor, step_index)`.
pub fn parse_audio_sync(data: &[u8]) -> Option<(u16, i16, u8)> {
    if data.len() < 7 || data[0] != 0x0a || data[6] > 88 {
        return None;
    }
    Some((
        u16::from_be_bytes([data[2], data[3]]),
        i16::from_be_bytes([data[4], data[5]]),
        data[6],
    ))
}

/// Parses `GET_CAPS_RESP` for both wire layouts:
/// - v0.x: `[0x0b, ver(2), codecs(2, BE), frame_len(2, BE), notify_len(2, BE)]`
/// - v1.0: `[0x0b, ver(2), codecs(1), interaction(1), frame_len(2, BE), ...]` (trailing bytes ignored)
pub fn parse_caps_resp(data: &[u8]) -> Option<AtvvCaps> {
    if data.len() < 7 || data[0] != 0x0b {
        return None;
    }
    let version = u16::from_be_bytes([data[1], data[2]]);
    let frame_len = u16::from_be_bytes([data[5], data[6]]);
    if version >= 0x0100 {
        if !(MIN_FRAME_LEN..=MAX_FRAME_LEN).contains(&usize::from(frame_len)) {
            return None;
        }
        return Some(AtvvCaps {
            version,
            codecs: u16::from(data[3]),
            frame_len,
            notify_len: 0,
        });
    }
    if data.len() < 9 || !(MIN_FRAME_LEN..=MAX_FRAME_LEN).contains(&usize::from(frame_len)) {
        return None;
    }
    Some(AtvvCaps {
        version,
        codecs: u16::from_be_bytes([data[3], data[4]]),
        frame_len,
        notify_len: u16::from_be_bytes([data[7], data[8]]),
    })
}

/// Builds `MIC_OPEN`: `[0x0c, 0x00]` on v1.0, `[0x0c, 0x00, codec_id]` on v0.x.
pub fn mic_open_command(caps: &AtvvCaps) -> Vec<u8> {
    if caps.is_v10() {
        vec![0x0c, 0x00]
    } else {
        vec![0x0c, 0x00, caps.codec_id()]
    }
}

/// Builds `MIC_CLOSE`: `[0x0d, stream_id]` on v1.0 (full 8-bit stream counter),
/// `[0x0d]` on v0.x.
pub fn mic_close_command(caps: &AtvvCaps, stream_id: u8) -> Vec<u8> {
    if caps.is_v10() {
        vec![0x0d, stream_id]
    } else {
        vec![0x0d]
    }
}

/// Builds the v1.0 stream keepalive `[0x0e, stream_id]`; v0.x has none.
pub fn mic_keepalive_command(caps: &AtvvCaps, stream_id: u8) -> Option<[u8; 2]> {
    caps.is_v10().then_some([0x0e, stream_id])
}

/// Parses `AUDIO_START (0x04)` into `(reason, stream_id)`; short frames default
/// to `(0, 0)` (software stream).
pub fn parse_audio_start(data: &[u8]) -> Option<(u8, u8)> {
    if data.first() != Some(&0x04) {
        return None;
    }
    if data.len() >= 4 {
        Some((data[1], data[3]))
    } else {
        Some((0, 0))
    }
}

pub const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(20);
pub const KEEPALIVE_ACTIVE_WINDOW: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceDeviceCommand {
    OpenMic,
    CloseMic,
}

#[derive(Clone)]
pub struct VoiceBridgeHandle {
    tx: async_channel::Sender<VoiceDeviceCommand>,
}

impl VoiceBridgeHandle {
    pub fn channel() -> (Self, async_channel::Receiver<VoiceDeviceCommand>) {
        let (tx, rx) = async_channel::unbounded();
        (Self { tx }, rx)
    }

    pub fn open_mic(&self) {
        let _ = self.tx.try_send(VoiceDeviceCommand::OpenMic);
    }

    pub fn close_mic(&self) {
        let _ = self.tx.try_send(VoiceDeviceCommand::CloseMic);
    }
}

#[derive(Debug, Default)]
pub struct AtvvMicController {
    caps: Option<AtvvCaps>,
    stream: Option<(u8, u8)>,
    open_sent: bool,
    mic_wanted: bool,
    next_keepalive_at: Option<Instant>,
}

impl AtvvMicController {
    pub fn set_caps(&mut self, caps: AtvvCaps) {
        self.caps = Some(caps);
    }

    pub fn on_command(&mut self, cmd: VoiceDeviceCommand, now: Instant) -> Option<Vec<u8>> {
        match cmd {
            VoiceDeviceCommand::OpenMic => {
                self.mic_wanted = true;
                let caps = self.caps?;
                if self.stream.is_none() && !self.open_sent {
                    self.open_sent = true;
                    self.next_keepalive_at = Some(now + KEEPALIVE_INTERVAL);
                    Some(mic_open_command(&caps))
                } else {
                    None
                }
            }
            VoiceDeviceCommand::CloseMic => {
                self.mic_wanted = false;
                let caps = self.caps?;
                let close_id = self
                    .stream
                    .map(|(stream_id, _)| stream_id)
                    .or(self.open_sent.then_some(0));
                self.open_sent = false;
                self.stream = None;
                self.next_keepalive_at = None;
                close_id.map(|stream_id| mic_close_command(&caps, stream_id))
            }
        }
    }

    pub fn on_control(&mut self, data: &[u8], now: Instant) -> Option<Vec<u8>> {
        if let Some((reason, stream_id)) = parse_audio_start(data) {
            self.open_sent = false;
            if reason == 0 && !self.mic_wanted {
                self.stream = None;
                self.next_keepalive_at = None;
                return self.caps.map(|caps| mic_close_command(&caps, stream_id));
            }
            self.stream = Some((stream_id, reason));
            self.next_keepalive_at = Some(now + KEEPALIVE_INTERVAL);
            return None;
        }
        if data.first() == Some(&0x00) {
            self.stream = None;
            self.open_sent = false;
            self.next_keepalive_at = None;
            if self.mic_wanted
                && let Some(caps) = self.caps
            {
                self.open_sent = true;
                self.next_keepalive_at = Some(now + KEEPALIVE_INTERVAL);
                return Some(mic_open_command(&caps));
            }
        }
        None
    }

    pub fn tick(&mut self, now: Instant, last_audio_at: Instant) -> Option<[u8; 2]> {
        let caps = self.caps.filter(|c| c.is_v10())?;
        let (stream_id, _) = self.stream?;
        let deadline = self.next_keepalive_at?;
        if now >= deadline && now.saturating_duration_since(last_audio_at) < KEEPALIVE_ACTIVE_WINDOW
        {
            self.next_keepalive_at = Some(now + KEEPALIVE_INTERVAL);
            return mic_keepalive_command(&caps, stream_id);
        }
        None
    }
}
