use sofadec_core::VoiceMode;
use sofadec_platform::TextInjector;
use sofadec_platform_linux::asr::{AsrError, AsrHandle, AsrOutcome, spawn_asr_worker};
use sofadec_platform_linux::x11_text::X11TextInjector;

use crate::engine::{Engine, EngineEvent, InternalEvent};

impl Engine {
    pub(crate) fn start_asr_pipeline(&mut self) {
        let asr_tx_internal = self.internal_tx.clone();
        let handle = spawn_asr_worker(self.settings.asr.clone(), move |outcome| {
            let _ = asr_tx_internal.send(InternalEvent::AsrCompleted(outcome));
        });
        self.asr_tx = Some(handle.utterance_sender());
        self.asr = Some(handle);
        self.maybe_prewarm_asr();
    }

    pub(crate) fn sync_asr_settings(&self) {
        if let Some(asr) = &self.asr {
            asr.update_settings(&self.settings.asr);
            self.maybe_prewarm_asr();
        }
    }

    fn maybe_prewarm_asr(&self) {
        let has_asr_slot = self
            .settings
            .voice_slots
            .values()
            .any(|slot| slot.enabled && slot.mode == VoiceMode::Asr);
        if has_asr_slot && let Some(asr) = &self.asr {
            asr.warmup();
        }
    }

    pub(crate) fn handle_asr_outcome(&mut self, outcome: AsrOutcome) {
        match outcome.result {
            Ok(text) => {
                let injected = self.settings.asr.inject_text && self.inject_asr_text(&text);
                self.emit(EngineEvent::AsrText {
                    button: outcome.button,
                    text,
                    injected,
                });
            }
            Err(AsrError::NoSpeech) => {
                tracing::debug!("ASR utterance contained no recognizable speech");
                self.emit(EngineEvent::AsrText {
                    button: outcome.button,
                    text: String::new(),
                    injected: false,
                });
            }
            Err(err) => {
                self.report_error(err.to_string());
            }
        }
    }

    fn inject_asr_text(&mut self, text: &str) -> bool {
        if self.text_injector.is_none() && !self.text_injector_failed {
            match X11TextInjector::connect() {
                Ok(injector) => self.text_injector = Some(Box::new(injector)),
                Err(err) => {
                    self.text_injector_failed = true;
                    self.report_error(format!("文字上屏初始化失败: {err}"));
                }
            }
        }
        let Some(injector) = self.text_injector.as_mut() else {
            return false;
        };
        match injector.type_text(text) {
            Ok(()) => true,
            Err(err) => {
                self.text_injector = None;
                self.report_error(format!("文字上屏失败: {err}"));
                false
            }
        }
    }

    #[doc(hidden)]
    pub fn test_attach_asr(&mut self, handle: AsrHandle) {
        self.asr_tx = Some(handle.utterance_sender());
        self.asr = Some(handle);
        self.sync_voice_worker();
    }

    #[doc(hidden)]
    pub fn set_text_injector(&mut self, injector: Box<dyn TextInjector>) {
        self.text_injector = Some(injector);
        self.text_injector_failed = false;
    }

    #[doc(hidden)]
    pub fn test_spawn_asr_with(
        &mut self,
        factory: Box<dyn sofadec_platform_linux::asr::RecognizerFactory>,
    ) {
        let tx = self.internal_tx.clone();
        let handle = sofadec_platform_linux::asr::spawn_asr_worker_with(
            self.settings.asr.clone(),
            factory,
            move |outcome| {
                let _ = tx.send(InternalEvent::AsrCompleted(outcome));
            },
        );
        self.test_attach_asr(handle);
    }
}
