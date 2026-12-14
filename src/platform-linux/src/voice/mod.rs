//! ATVV voice audio capture: stream reassembly, IMA ADPCM decoding, and WAV persistence.
//!
//! [`spawn_capture_worker`] runs a dedicated thread consuming [`WorkerMsg`]
//! values (decoupled from the BLE transport in `atvv`) and reports lifecycle
//! events through the supplied `emit` callback.

pub mod adpcm;
pub mod deesser;
pub mod dsp;
pub mod noise;
pub mod plosive;
pub mod reassemble;
pub mod resample;
pub mod routing;
pub mod wav;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

use sofadec_core::{ButtonId, VoiceCaptureSettings, VoiceMode};
use sofadec_platform::{VoiceCapture, VoiceCaptureEvent};

use adpcm::{DEFAULT_FRAME_LEN, ImaAdpcmDecoder, SAMPLES_PER_DEFAULT_FRAME, parse_frame};
use dsp::postprocess;
use reassemble::FrameReassembler;
pub use routing::{FinishedRoute, PcmChunk, Utterance, VoiceRouting};

/// Maximum idle gap between audio packets before an active session is finalized.
pub const INACTIVITY_TIMEOUT: Duration = Duration::from_millis(600);
/// Grace period after `EndOfSpeech` to drain trailing RX packets still in flight.
pub const TAIL_DRAIN_WINDOW: Duration = Duration::from_millis(150);
/// Idle wake-up interval used to observe enable/disable changes promptly.
const IDLE_POLL_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioEvent {
    Caps {
        version: u16,
        codecs: u16,
        frame_len: u16,
        notify_len: u16,
    },
    /// ATVV v1.0 `AUDIO_START (0x04)`: resets the continuous ADPCM decoder.
    SessionStart,
    /// ATVV v1.0 `AUDIO_SYNC (0x0a)`: immediately resynchronizes the decoder state.
    Sync {
        seq: u16,
        predictor: i16,
        step_index: u8,
    },
    Packet(Vec<u8>),
}

#[derive(Debug, Clone)]
pub enum WorkerMsg {
    Audio(AudioEvent),
    BeginSession { button: ButtonId, mode: VoiceMode },
    EndOfSpeech,
    UpdateConfig(VoiceCaptureSettings),
    UpdateRouting(VoiceRouting),
    Shutdown,
}

/// Handle to the background voice capture worker.
pub struct CaptureHandle {
    tx: mpsc::Sender<WorkerMsg>,
    enabled: Arc<AtomicBool>,
    join: Mutex<Option<JoinHandle<()>>>,
}

impl CaptureHandle {
    pub fn sender(&self) -> mpsc::Sender<WorkerMsg> {
        self.tx.clone()
    }

    pub fn update_config(&self, cfg: &VoiceCaptureSettings) {
        self.enabled.store(cfg.enabled, Ordering::Release);
        let _ = self.tx.send(WorkerMsg::UpdateConfig(cfg.clone()));
    }

    pub fn update_routing(&self, routing: VoiceRouting) {
        let _ = self.tx.send(WorkerMsg::UpdateRouting(routing));
    }

    fn stop_and_join(&self) {
        let _ = self.tx.send(WorkerMsg::Shutdown);
        if let Ok(mut guard) = self.join.lock() {
            if let Some(handle) = guard.take() {
                // Avoid deadlocking if shutdown is triggered from the worker callback.
                if handle.thread().id() != thread::current().id() {
                    let _ = handle.join();
                }
            }
        }
    }
}

impl VoiceCapture for CaptureHandle {
    fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Release);
    }

    fn shutdown(&self) {
        self.stop_and_join();
    }
}

impl Drop for CaptureHandle {
    fn drop(&mut self) {
        self.stop_and_join();
    }
}

/// Spawns the voice capture worker thread.
///
/// Recordings are written to `cfg.output_dir` (or `default_output_dir` when unset).
pub fn spawn_capture_worker(
    cfg: VoiceCaptureSettings,
    default_output_dir: PathBuf,
    emit: impl Fn(VoiceCaptureEvent) + Send + 'static,
) -> CaptureHandle {
    let enabled = Arc::new(AtomicBool::new(cfg.enabled));
    let worker_enabled = Arc::clone(&enabled);
    let (tx, rx) = mpsc::channel();

    let join = thread::Builder::new()
        .name("sofadec-voice-capture".into())
        .spawn(move || {
            run_worker(cfg, default_output_dir, worker_enabled, rx, emit);
        })
        .map_err(|err| {
            tracing::warn!("failed to spawn voice capture worker thread: {err}");
        })
        .ok();

    CaptureHandle {
        tx,
        enabled,
        join: Mutex::new(join),
    }
}

struct ActiveSession {
    started_at: Instant,
    last_packet_at: Instant,
    button: Option<ButtonId>,
    mode: VoiceMode,
    samples: Vec<i16>,
}

#[derive(Debug)]
struct VoiceDecoder {
    version: u16,
    codecs: Option<u16>,
    reassembler: FrameReassembler,
    v10_decoder: ImaAdpcmDecoder,
    v10_pending: Vec<u8>,
    v10_seq: u16,
}

impl VoiceDecoder {
    fn new() -> Self {
        Self {
            version: 0x0004,
            codecs: None,
            reassembler: FrameReassembler::new(DEFAULT_FRAME_LEN),
            v10_decoder: ImaAdpcmDecoder::default(),
            v10_pending: Vec::new(),
            v10_seq: 0,
        }
    }

    fn is_v10(&self) -> bool {
        self.version >= 0x0100
    }

    fn reset_stream(&mut self) {
        self.reassembler.clear();
        self.v10_pending.clear();
        self.v10_decoder = ImaAdpcmDecoder::default();
        self.v10_seq = 0;
    }

    fn decode_packet(&mut self, data: &[u8], out: &mut Vec<i16>) {
        if !self.is_v10() {
            for frame in self.reassembler.push(data) {
                match parse_frame(&frame) {
                    Ok(decoded) => out.extend_from_slice(&decoded.samples),
                    Err(err) => {
                        tracing::debug!(?err, "skipping invalid ATVV audio frame");
                    }
                }
            }
            return;
        }
        // v1.0 frames are headerless raw IMA ADPCM with continuous decoder state.
        self.v10_pending.extend_from_slice(data);
        let frame_len = self.reassembler.frame_len();
        while self.v10_pending.len() >= frame_len {
            self.v10_decoder
                .decode_payload(&self.v10_pending[..frame_len], out);
            self.v10_pending.drain(..frame_len);
            self.v10_seq = self.v10_seq.wrapping_add(1);
        }
    }

    fn flush_tail(&mut self, out: &mut Vec<i16>) {
        if self.is_v10() && !self.v10_pending.is_empty() {
            self.v10_decoder.decode_payload(&self.v10_pending, out);
        }
        self.reset_stream();
    }

    fn apply_sync(&mut self, seq: u16, predictor: i16, step_index: u8) {
        if !self.is_v10() {
            return;
        }
        // A partial frame buffered before AUDIO_SYNC belongs to the broken
        // pre-sync stream; drop it so nibble alignment restarts cleanly.
        self.v10_pending.clear();
        match ImaAdpcmDecoder::new(predictor, step_index) {
            Ok(decoder) => {
                self.v10_decoder = decoder;
                self.v10_seq = seq;
                tracing::debug!(seq, predictor, step_index, "ATVV decoder resynchronized");
            }
            Err(err) => tracing::debug!(?err, "ignoring invalid ATVV AUDIO_SYNC"),
        }
    }
}

fn run_worker<F: Fn(VoiceCaptureEvent)>(
    cfg: VoiceCaptureSettings,
    default_output_dir: PathBuf,
    enabled: Arc<AtomicBool>,
    rx: mpsc::Receiver<WorkerMsg>,
    emit: F,
) {
    let mut output_dir = cfg.output_dir.unwrap_or(default_output_dir.clone());
    let mut max_duration = Duration::from_secs(u64::from(cfg.max_duration_secs.max(1)));
    let mut decoder = VoiceDecoder::new();
    let mut session: Option<ActiveSession> = None;
    let mut end_of_speech_at: Option<Instant> = None;
    let mut routing = VoiceRouting::default();
    let mut pending_routing: Option<VoiceRouting> = None;
    let mut pending_slot: Option<(ButtonId, VoiceMode)> = None;

    loop {
        if session.is_some() && !enabled.load(Ordering::Acquire) {
            discard_session(&mut session, &mut decoder, &emit);
            end_of_speech_at = None;
        }

        let timeout = match &session {
            Some(active) => {
                let now = Instant::now();
                let mut deadline = (active.last_packet_at + INACTIVITY_TIMEOUT)
                    .min(active.started_at + max_duration);
                if let Some(released_at) = end_of_speech_at {
                    deadline = deadline.min(released_at + TAIL_DRAIN_WINDOW);
                }
                deadline.saturating_duration_since(now)
            }
            None => IDLE_POLL_INTERVAL,
        };

        match rx.recv_timeout(timeout) {
            Ok(WorkerMsg::Audio(AudioEvent::Caps {
                version,
                codecs,
                frame_len,
                notify_len,
            })) => {
                tracing::debug!(
                    version = format_args!("{:#06x}", version),
                    codecs,
                    frame_len,
                    notify_len,
                    "ATVV audio capabilities updated"
                );
                decoder.version = version;
                decoder.codecs = Some(codecs);
                decoder.reassembler.set_frame_len(usize::from(frame_len));
                decoder.reset_stream();
            }
            Ok(WorkerMsg::Audio(AudioEvent::SessionStart)) => {
                decoder.reset_stream();
            }
            Ok(WorkerMsg::Audio(AudioEvent::Sync {
                seq,
                predictor,
                step_index,
            })) => {
                decoder.apply_sync(seq, predictor, step_index);
            }
            Ok(WorkerMsg::Audio(AudioEvent::Packet(data))) => {
                if !enabled.load(Ordering::Acquire) {
                    discard_session(&mut session, &mut decoder, &emit);
                    end_of_speech_at = None;
                    continue;
                }
                let now = Instant::now();
                if session.is_none() {
                    end_of_speech_at = None;
                    decoder.reassembler.clear();
                    emit(VoiceCaptureEvent::Started);
                }
                let (button, mode) = pending_slot
                    .map(|(btn, mode)| (Some(btn), mode))
                    .unwrap_or((None, VoiceMode::Record));
                let active = session.get_or_insert_with(|| ActiveSession {
                    started_at: now,
                    last_packet_at: now,
                    button,
                    mode,
                    samples: Vec::new(),
                });
                active.last_packet_at = now;
                let mut chunk = Vec::new();
                decoder.decode_packet(&data, &mut chunk);
                if routing.has_vmic() {
                    let sr = wav::sample_rate_from_codecs(decoder.codecs);
                    routing.fanout_chunk(&chunk, sr);
                }
                active.samples.extend_from_slice(&chunk);
                if active.started_at.elapsed() >= max_duration {
                    end_of_speech_at = None;
                    let still_enabled = enabled.load(Ordering::Acquire);
                    finish_session(
                        &mut session,
                        &mut decoder,
                        &output_dir,
                        still_enabled,
                        &routing,
                        &emit,
                    );
                    routing = pending_routing.take().unwrap_or(routing);
                }
            }
            Ok(WorkerMsg::BeginSession { button, mode }) => {
                pending_slot = Some((button, mode));
                if let Some(active) = session.as_mut()
                    && active.button.is_none()
                {
                    active.button = Some(button);
                    active.mode = mode;
                }
            }
            Ok(WorkerMsg::EndOfSpeech) => {
                if session.is_some() {
                    end_of_speech_at.get_or_insert_with(Instant::now);
                } else {
                    decoder.reset_stream();
                }
            }
            Ok(WorkerMsg::UpdateConfig(new_cfg)) => {
                enabled.store(new_cfg.enabled, Ordering::Release);
                output_dir = new_cfg
                    .output_dir
                    .unwrap_or_else(|| default_output_dir.clone());
                max_duration = Duration::from_secs(u64::from(new_cfg.max_duration_secs.max(1)));
            }
            Ok(WorkerMsg::UpdateRouting(new_routing)) => {
                if session.is_some() {
                    pending_routing = Some(new_routing);
                } else {
                    routing = new_routing;
                }
            }
            Ok(WorkerMsg::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                let still_enabled = enabled.load(Ordering::Acquire);
                finish_session(
                    &mut session,
                    &mut decoder,
                    &output_dir,
                    still_enabled,
                    &routing,
                    &emit,
                );
                break;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let drained = end_of_speech_at.is_some_and(|at| at.elapsed() >= TAIL_DRAIN_WINDOW);
                if let Some(active) = &session {
                    if drained
                        || active.last_packet_at.elapsed() >= INACTIVITY_TIMEOUT
                        || active.started_at.elapsed() >= max_duration
                    {
                        end_of_speech_at = None;
                        let still_enabled = enabled.load(Ordering::Acquire);
                        finish_session(
                            &mut session,
                            &mut decoder,
                            &output_dir,
                            still_enabled,
                            &routing,
                            &emit,
                        );
                        if let Some(next) = pending_routing.take() {
                            routing = next;
                        }
                    }
                } else {
                    end_of_speech_at = None;
                }
            }
        }
    }
}

fn discard_session<F: Fn(VoiceCaptureEvent)>(
    session: &mut Option<ActiveSession>,
    decoder: &mut VoiceDecoder,
    emit: &F,
) {
    if session.take().is_some() {
        tracing::debug!("discarding in-progress voice session because capture is disabled");
        emit(VoiceCaptureEvent::Discarded {
            reason: String::new(),
        });
    }
    decoder.reset_stream();
}

fn finish_session<F: Fn(VoiceCaptureEvent)>(
    session: &mut Option<ActiveSession>,
    decoder: &mut VoiceDecoder,
    output_dir: &Path,
    capture_enabled: bool,
    routing: &VoiceRouting,
    emit: &F,
) {
    let Some(active) = session.take() else {
        decoder.reset_stream();
        return;
    };
    let mut active = active;
    let sample_rate = wav::sample_rate_from_codecs(decoder.codecs);
    let mut tail = Vec::new();
    decoder.flush_tail(&mut tail);
    if routing.has_vmic() {
        routing.fanout_chunk(&tail, sample_rate);
    }
    active.samples.extend_from_slice(&tail);
    if !capture_enabled {
        tracing::debug!("discarding voice session because capture is disabled");
        emit(VoiceCaptureEvent::Discarded {
            reason: String::new(),
        });
        return;
    }
    if active.samples.len() < SAMPLES_PER_DEFAULT_FRAME {
        tracing::debug!(
            samples = active.samples.len(),
            "discarding short/empty session"
        );
        emit(VoiceCaptureEvent::Discarded {
            reason: String::new(),
        });
        return;
    }

    let now = SystemTime::now();
    // Opt-in raw dump (SOFADEC_DEBUG_RAW=1) pairs the pre-DSP PCM with the
    // processed WAV under raw/<same-stem>.wav for offline algorithm tuning.
    if std::env::var_os("SOFADEC_DEBUG_RAW").is_some() {
        let raw_dir = output_dir.join("raw");
        if let Err(err) = wav::write_wav_at(&raw_dir, sample_rate, &active.samples, now) {
            tracing::warn!(?err, "failed to persist raw debug WAV");
        }
    }
    // SenseVoice has its own acoustic frontend; only master audio bound for WAV.
    let direct = (active.mode == VoiceMode::Vmic && routing.has_vmic())
        || (active.mode == VoiceMode::Asr && routing.has_asr());
    if !direct {
        postprocess(&mut active.samples, sample_rate);
    }
    if routing.route_finished(active.button, active.mode, &active.samples, sample_rate)
        != FinishedRoute::WavFallback
    {
        emit(VoiceCaptureEvent::Discarded {
            reason: String::new(),
        });
        return;
    }
    let duration_ms = (active.samples.len() as u64).saturating_mul(1_000) / u64::from(sample_rate);
    match wav::write_wav_at(output_dir, sample_rate, &active.samples, now) {
        Ok(path) => emit(VoiceCaptureEvent::Saved { path, duration_ms }),
        Err(err) => {
            tracing::warn!(?err, "failed to persist ATVV voice recording");
            emit(VoiceCaptureEvent::Discarded {
                reason: format!("failed to write WAV: {err}"),
            });
        }
    }
}
