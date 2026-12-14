//! Offline ASR worker: consumes finished utterances off the capture thread,
//! lazily loads SenseVoice, and reports recognized text back to the engine.

pub mod correct;
pub mod model;
pub mod recognizer;

use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use sofadec_core::{AsrSettings, ButtonId};
use thiserror::Error;

use crate::voice::Utterance;
pub use recognizer::{RecognizerFactory, SherpaFactory, SpeechRecognizer};

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AsrError {
    #[error("本地语音模型未安装，请先在「设置 → 语音识别」中下载")]
    ModelMissing,
    #[error("没有听清内容")]
    NoSpeech,
    #[error("语音模型下载失败: {0}")]
    Download(String),
    #[error("语音模型校验失败（SHA-256 不匹配）: {0}")]
    Checksum(String),
    #[error("语音识别失败: {0}")]
    Recognize(String),
    #[error("语音模型下载已取消")]
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsrOutcome {
    pub button: Option<ButtonId>,
    pub result: Result<String, AsrError>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AsrWorkerStatus {
    Idle,
    Recognizing,
    Disabled,
}

enum AsrControl {
    UpdateSettings(AsrSettings),
    Warmup,
    Shutdown,
}

pub struct AsrHandle {
    utt_tx: mpsc::Sender<Utterance>,
    ctrl_tx: mpsc::Sender<AsrControl>,
    join: Option<JoinHandle<()>>,
}

impl AsrHandle {
    pub fn utterance_sender(&self) -> mpsc::Sender<Utterance> {
        self.utt_tx.clone()
    }

    pub fn update_settings(&self, settings: &AsrSettings) {
        let _ = self
            .ctrl_tx
            .send(AsrControl::UpdateSettings(settings.clone()));
    }

    /// Loads the recognizer in the background before the first utterance ends.
    pub fn warmup(&self) {
        let _ = self.ctrl_tx.send(AsrControl::Warmup);
    }

    pub fn shutdown(&mut self) {
        let _ = self.ctrl_tx.send(AsrControl::Shutdown);
        if let Some(join) = self.join.take() {
            if join.thread().id() != thread::current().id() {
                let _ = join.join();
            }
        }
    }
}

impl Drop for AsrHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub fn spawn_asr_worker(
    settings: AsrSettings,
    on_outcome: impl Fn(AsrOutcome) + Send + 'static,
) -> AsrHandle {
    spawn_asr_worker_with(settings, Box::new(SherpaFactory), on_outcome)
}

pub fn spawn_asr_worker_with(
    settings: AsrSettings,
    factory: Box<dyn RecognizerFactory>,
    on_outcome: impl Fn(AsrOutcome) + Send + 'static,
) -> AsrHandle {
    let (utt_tx, utt_rx) = mpsc::channel();
    let (ctrl_tx, ctrl_rx) = mpsc::channel();
    let join = thread::Builder::new()
        .name("sofadec-asr".into())
        .spawn(move || run_asr_worker(settings, factory, utt_rx, ctrl_rx, on_outcome))
        .map_err(|err| {
            tracing::warn!("failed to spawn ASR worker thread: {err}");
        })
        .ok();
    AsrHandle {
        utt_tx,
        ctrl_tx,
        join,
    }
}

fn apply_controls(
    settings: &mut AsrSettings,
    recognizer: &mut Option<Box<dyn SpeechRecognizer>>,
    warmup_attempted: &mut bool,
    factory: &dyn RecognizerFactory,
    ctrl_rx: &mpsc::Receiver<AsrControl>,
) -> bool {
    while let Ok(ctrl) = ctrl_rx.try_recv() {
        match ctrl {
            AsrControl::UpdateSettings(new_settings) => {
                if new_settings != *settings {
                    let mut model_a = new_settings.clone();
                    let mut model_b = settings.clone();
                    model_a.corrections.clear();
                    model_b.corrections.clear();
                    if model_a == model_b {
                        if let Some(active) = recognizer.as_mut() {
                            active.set_corrections(&new_settings.corrections);
                        }
                    } else {
                        *recognizer = None;
                        *warmup_attempted = false;
                    }
                    *settings = new_settings;
                }
            }
            AsrControl::Warmup => {
                if recognizer.is_none() && !*warmup_attempted {
                    *warmup_attempted = true;
                    match factory.create(settings) {
                        Ok(created) => *recognizer = Some(created),
                        Err(err) => tracing::debug!(?err, "ASR model prewarm skipped"),
                    }
                }
            }
            AsrControl::Shutdown => return false,
        }
    }
    true
}

fn run_asr_worker(
    mut settings: AsrSettings,
    factory: Box<dyn RecognizerFactory>,
    utt_rx: mpsc::Receiver<Utterance>,
    ctrl_rx: mpsc::Receiver<AsrControl>,
    on_outcome: impl Fn(AsrOutcome),
) {
    let mut recognizer: Option<Box<dyn SpeechRecognizer>> = None;
    let mut warmup_attempted = false;
    loop {
        if !apply_controls(
            &mut settings,
            &mut recognizer,
            &mut warmup_attempted,
            factory.as_ref(),
            &ctrl_rx,
        ) {
            return;
        }
        match utt_rx.recv_timeout(Duration::from_millis(100)) {
            Ok(utterance) => {
                if utterance.samples.is_empty() {
                    continue;
                }
                // Settings may have arrived while parked in recv_timeout.
                if !apply_controls(
                    &mut settings,
                    &mut recognizer,
                    &mut warmup_attempted,
                    factory.as_ref(),
                    &ctrl_rx,
                ) {
                    return;
                }
                if recognizer.is_none() {
                    match factory.create(&settings) {
                        Ok(created) => recognizer = Some(created),
                        Err(err) => {
                            on_outcome(AsrOutcome {
                                button: utterance.button,
                                result: Err(err),
                            });
                            continue;
                        }
                    }
                }
                let started = Instant::now();
                let result = recognizer
                    .as_mut()
                    .expect("recognizer initialized above")
                    .transcribe(&utterance.samples, utterance.sample_rate);
                tracing::debug!(
                    audio_ms = utterance.duration_ms,
                    decode_ms = started.elapsed().as_millis() as u64,
                    "ASR transcription finished"
                );
                on_outcome(AsrOutcome {
                    button: utterance.button,
                    result,
                });
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}
