use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use sofadec_core::{ButtonId, VoiceMode};
use sofadec_platform::VoiceCaptureEvent;

use super::adpcm::SAMPLES_PER_DEFAULT_FRAME;
use super::dsp::postprocess;
use super::{
    FinishedRoute, INACTIVITY_TIMEOUT, TAIL_DRAIN_WINDOW, VoiceDecoder, VoiceRouting, wav,
};

pub(super) struct ActiveSession {
    started_at: Instant,
    last_packet_at: Instant,
    button: Option<ButtonId>,
    mode: VoiceMode,
    latched: bool,
    samples: Vec<i16>,
}

impl ActiveSession {
    pub(super) fn new(
        button: Option<ButtonId>,
        mode: VoiceMode,
        latched: bool,
        now: Instant,
    ) -> Self {
        Self {
            started_at: now,
            last_packet_at: now,
            button,
            mode,
            latched,
            samples: Vec::new(),
        }
    }

    pub(super) fn button(&self) -> Option<ButtonId> {
        self.button
    }

    pub(super) fn set_button(&mut self, button: ButtonId) {
        self.button = Some(button);
    }

    pub(super) fn set_mode(&mut self, mode: VoiceMode) {
        self.mode = mode;
    }

    pub(super) fn touch(&mut self, now: Instant) {
        self.last_packet_at = now;
    }

    pub(super) fn push_samples(&mut self, chunk: &[i16]) {
        self.samples.extend_from_slice(chunk);
    }

    pub(super) fn started_at(&self) -> Instant {
        self.started_at
    }

    pub(super) fn set_latched(&mut self, latched: bool, now: Instant) {
        self.latched = latched;
        if !latched {
            self.last_packet_at = now;
        }
    }

    pub(super) fn deadline(
        &self,
        max_duration: Duration,
        end_of_speech_at: Option<Instant>,
    ) -> Instant {
        let cap = self.started_at + max_duration;
        let mut deadline = if self.latched {
            cap
        } else {
            (self.last_packet_at + INACTIVITY_TIMEOUT).min(cap)
        };
        if let Some(released_at) = end_of_speech_at {
            deadline = deadline.min(released_at + TAIL_DRAIN_WINDOW);
        }
        deadline
    }

    pub(super) fn is_expired(
        &self,
        max_duration: Duration,
        end_of_speech_at: Option<Instant>,
    ) -> bool {
        end_of_speech_at.is_some_and(|at| at.elapsed() >= TAIL_DRAIN_WINDOW)
            || self.started_at.elapsed() >= max_duration
            || (!self.latched && self.last_packet_at.elapsed() >= INACTIVITY_TIMEOUT)
    }
}

pub(super) fn discard_session<F: Fn(VoiceCaptureEvent)>(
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

pub(super) fn finish_session<F: Fn(VoiceCaptureEvent)>(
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
