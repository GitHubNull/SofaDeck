use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::*;
use sofadec_core::{AsrCorrection, ButtonId, VoiceMode, VoiceSlotSettings};
use sofadec_engine::EngineCommand;
use sofadec_platform_linux::asr::AsrError;
use sofadec_platform_linux::asr::model::{
    DownloadProgress, MODEL_BASE_URLS, UreqFetcher, inspect_model, install_model, remove_model,
};
use sofadec_platform_linux::vmic::VirtualMicStatus;

use crate::app::DeckApp;
use crate::pages::asr_settings::AsrModelUiState;

enum AsrDownloadMsg {
    Progress(DownloadProgress),
    Done(Result<PathBuf, AsrError>),
}

impl DeckApp {
    pub fn set_virtual_mic_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.virtual_mic.enabled = enabled;
        self.virtual_mic_status = if enabled {
            VirtualMicStatus::Running {
                source_name: self.settings.virtual_mic.source_name.clone(),
            }
        } else {
            VirtualMicStatus::Disabled
        };
        self.sync_voice_settings(cx);
    }

    pub fn set_voice_slot_enabled(
        &mut self,
        button: ButtonId,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        self.settings.voice_slots.entry(button).or_default().enabled = enabled;
        self.sync_voice_settings(cx);
    }

    pub fn set_voice_slot_mode(
        &mut self,
        button: ButtonId,
        mode: VoiceMode,
        cx: &mut Context<Self>,
    ) {
        self.settings.voice_slots.entry(button).or_default().mode = mode;
        self.sync_voice_settings(cx);
    }

    pub fn set_voice_slot_latch(&mut self, button: ButtonId, latch: bool, cx: &mut Context<Self>) {
        self.settings.voice_slots.entry(button).or_default().latch = latch;
        self.sync_voice_settings(cx);
    }

    pub fn add_voice_slot(&mut self, button: ButtonId, cx: &mut Context<Self>) {
        self.settings.voice_slots.insert(
            button,
            VoiceSlotSettings {
                enabled: true,
                mode: VoiceMode::Record,
                latch: true,
            },
        );
        self.sync_voice_settings(cx);
    }

    pub fn remove_voice_slot(&mut self, button: ButtonId, cx: &mut Context<Self>) {
        self.settings.voice_slots.remove(&button);
        self.sync_voice_settings(cx);
    }

    pub fn set_asr_language(&mut self, code: &str, cx: &mut Context<Self>) {
        self.settings.asr.language = code.to_string();
        self.sync_voice_settings(cx);
    }

    pub fn set_asr_num_threads(&mut self, threads: u32, cx: &mut Context<Self>) {
        self.settings.asr.num_threads = threads.clamp(1, 4);
        self.sync_voice_settings(cx);
    }

    pub fn set_asr_use_itn(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.asr.use_itn = enabled;
        self.sync_voice_settings(cx);
    }

    pub fn set_asr_inject_text(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.asr.inject_text = enabled;
        self.sync_voice_settings(cx);
    }

    pub fn set_asr_corrections(&mut self, rules: Vec<AsrCorrection>, cx: &mut Context<Self>) {
        self.settings.asr.corrections = rules;
        self.sync_voice_settings(cx);
    }

    pub fn refresh_asr_model_state(&mut self, cx: &mut Context<Self>) {
        self.asr_model_state =
            AsrModelUiState::from_status(inspect_model(self.settings.asr.model_dir.as_deref()));
        cx.notify();
    }

    pub fn start_asr_model_download(&mut self, cx: &mut Context<Self>) {
        if self.asr_download_cancel.is_some() {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.asr_download_cancel = Some(cancel.clone());
        self.asr_model_state = AsrModelUiState::Downloading {
            file_name: "tokens.txt",
            downloaded: 0,
            total: None,
        };
        let dir = self.settings.asr.model_dir.clone();
        let (tx, rx) = async_channel::bounded(64);
        std::thread::Builder::new()
            .name("sofadec-asr-download".into())
            .spawn(move || {
                let mut fetcher = UreqFetcher::default();
                let result = install_model(
                    dir.as_deref(),
                    &mut fetcher,
                    MODEL_BASE_URLS,
                    &cancel,
                    &mut |progress| {
                        let _ = tx.try_send(AsrDownloadMsg::Progress(progress));
                    },
                );
                let _ = tx.send_blocking(AsrDownloadMsg::Done(result));
            })
            .ok();
        cx.spawn(async move |this, cx| {
            while let Ok(msg) = rx.recv().await {
                let is_done = matches!(msg, AsrDownloadMsg::Done(_));
                let finished = this
                    .update(cx, |this, cx| {
                        this.asr_download_cancel = None;
                        match msg {
                            AsrDownloadMsg::Progress(p) => {
                                this.asr_model_state = AsrModelUiState::Downloading {
                                    file_name: p.file_name,
                                    downloaded: p.downloaded_bytes,
                                    total: p.total_bytes,
                                };
                            }
                            AsrDownloadMsg::Done(Ok(_)) => {
                                this.refresh_asr_model_state(cx);
                            }
                            AsrDownloadMsg::Done(Err(AsrError::Cancelled)) => {
                                this.refresh_asr_model_state(cx);
                            }
                            AsrDownloadMsg::Done(Err(err)) => {
                                this.asr_model_state = AsrModelUiState::Failed(err.to_string());
                            }
                        }
                        cx.notify();
                    })
                    .is_err();
                if finished || is_done {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    pub fn cancel_asr_model_download(&mut self, _cx: &mut Context<Self>) {
        if let Some(cancel) = &self.asr_download_cancel {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn remove_asr_model(&mut self, cx: &mut Context<Self>) {
        if let Err(err) = remove_model(self.settings.asr.model_dir.as_deref()) {
            self.errors.push(format!("删除语音模型失败: {err}"));
        }
        self.refresh_asr_model_state(cx);
    }

    pub fn recording_dir(&self) -> std::path::PathBuf {
        if let Some(dir) = &self.settings.voice_capture.output_dir {
            return dir.clone();
        }
        directories::ProjectDirs::from("io", "sofadec", "sofadec")
            .map(|d| d.data_dir().join("recordings"))
            .unwrap_or_else(|| std::path::PathBuf::from("recordings"))
    }

    pub(crate) fn sync_voice_settings(&mut self, cx: &mut Context<Self>) {
        self.settings.normalize();
        if let Some(engine) = &self.engine {
            let _ = engine
                .commands
                .send(EngineCommand::UpdateSettings(self.settings.clone()));
        }
        self.persist_settings(cx);
    }
}
