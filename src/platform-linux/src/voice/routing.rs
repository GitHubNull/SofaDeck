use std::sync::mpsc;

use sofadec_core::{ButtonId, VoiceMode};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PcmChunk {
    pub samples: Vec<i16>,
    pub sample_rate: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Utterance {
    pub button: Option<ButtonId>,
    pub samples: Vec<i16>,
    pub sample_rate: u32,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinishedRoute {
    AsrDelivered,
    VmicStreamed,
    WavFallback,
}

/// Real-time PCM fanout (virtual mic) and end-of-utterance delivery (ASR).
///
/// Fanout uses `try_send` so a stalled virtual-mic reader can never block the
/// ATVV decode loop; utterance delivery uses an unbounded channel drained by
/// the ASR worker thread.
#[derive(Debug, Clone, Default)]
pub struct VoiceRouting {
    vmic_tx: Option<mpsc::SyncSender<PcmChunk>>,
    asr_tx: Option<mpsc::Sender<Utterance>>,
}

impl VoiceRouting {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_vmic(mut self, tx: mpsc::SyncSender<PcmChunk>) -> Self {
        self.vmic_tx = Some(tx);
        self
    }

    pub fn with_asr(mut self, tx: mpsc::Sender<Utterance>) -> Self {
        self.asr_tx = Some(tx);
        self
    }

    pub fn has_vmic(&self) -> bool {
        self.vmic_tx.is_some()
    }

    pub fn has_asr(&self) -> bool {
        self.asr_tx.is_some()
    }

    pub fn fanout_chunk(&self, samples: &[i16], sample_rate: u32) {
        if samples.is_empty() {
            return;
        }
        if let Some(tx) = &self.vmic_tx {
            let chunk = PcmChunk {
                samples: samples.to_vec(),
                sample_rate,
            };
            if tx.try_send(chunk).is_err() {
                tracing::debug!("virtual mic PCM consumer lagging or closed; dropping chunk");
            }
        }
    }

    pub fn route_finished(
        &self,
        button: Option<ButtonId>,
        mode: VoiceMode,
        samples: &[i16],
        sample_rate: u32,
    ) -> FinishedRoute {
        if mode == VoiceMode::Asr
            && let Some(tx) = &self.asr_tx
        {
            let utterance = Utterance {
                button,
                samples: samples.to_vec(),
                sample_rate,
                duration_ms: (samples.len() as u64).saturating_mul(1_000)
                    / u64::from(sample_rate.max(1)),
            };
            if tx.send(utterance).is_ok() {
                return FinishedRoute::AsrDelivered;
            }
            tracing::warn!("ASR utterance receiver closed; falling back to WAV");
        }
        if mode == VoiceMode::Vmic && self.vmic_tx.is_some() {
            return FinishedRoute::VmicStreamed;
        }
        FinishedRoute::WavFallback
    }
}
