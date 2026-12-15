use std::sync::mpsc;
use std::time::Instant;

use sofadec_core::{
    ButtonId, SettingsDoc, VoiceGestureDecision, VoiceGestureLatch, VoiceMode, VoiceSlotSettings,
};
use sofadec_platform::VoiceCaptureEvent;
use sofadec_platform_linux::vmic::{VirtualMic, VirtualMicStatus};
use sofadec_platform_linux::voice::WorkerMsg;
use sofadec_platform_linux::voice::routing::{PcmChunk, Utterance, VoiceRouting};

use crate::engine::{Engine, EngineEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceSessionState {
    Idle,
    Open { button: ButtonId },
    Latched { button: ButtonId },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceSessionEffect {
    Begin { button: ButtonId, mode: VoiceMode },
    End,
    None,
}

pub fn build_routing(
    settings: &SettingsDoc,
    vmic_tx: Option<mpsc::SyncSender<PcmChunk>>,
    asr_tx: Option<mpsc::Sender<Utterance>>,
) -> VoiceRouting {
    let mut routing = VoiceRouting::new();
    let wants_vmic = settings
        .voice_slots
        .values()
        .any(|s| s.enabled && s.mode == VoiceMode::Vmic);
    let wants_asr = settings
        .voice_slots
        .values()
        .any(|s| s.enabled && s.mode == VoiceMode::Asr);
    if wants_vmic && let Some(tx) = vmic_tx {
        routing = routing.with_vmic(tx);
    }
    if wants_asr && let Some(tx) = asr_tx {
        routing = routing.with_asr(tx);
    }
    routing
}

#[derive(Debug, Clone)]
pub struct VoiceSessionCoordinator {
    settings: SettingsDoc,
    owner: Option<ButtonId>,
    latch: VoiceGestureLatch,
}

impl VoiceSessionCoordinator {
    pub fn new(mut settings: SettingsDoc) -> Self {
        settings.normalize();
        Self {
            settings,
            owner: None,
            latch: VoiceGestureLatch::default(),
        }
    }

    pub fn settings(&self) -> &SettingsDoc {
        &self.settings
    }

    pub fn update_settings(&mut self, mut settings: SettingsDoc) -> VoiceSessionEffect {
        settings.normalize();
        let invalidated = self.owner.is_some_and(|button| {
            let old = self.settings.active_slot(button);
            let new = settings.active_slot(button);
            old != new
        });
        self.settings = settings;
        if invalidated {
            self.reset();
            VoiceSessionEffect::End
        } else {
            VoiceSessionEffect::None
        }
    }

    pub fn state(&self) -> VoiceSessionState {
        if let Some(button) = self.owner {
            if self.latch.is_latched() {
                VoiceSessionState::Latched { button }
            } else {
                VoiceSessionState::Open { button }
            }
        } else {
            VoiceSessionState::Idle
        }
    }

    pub fn owner(&self) -> Option<ButtonId> {
        self.owner
    }

    pub fn handle_edge(
        &mut self,
        button: ButtonId,
        pressed: bool,
        now: Instant,
    ) -> VoiceSessionEffect {
        if pressed {
            if self.owner.is_some_and(|active| active != button) {
                return VoiceSessionEffect::None;
            }
            let Some(slot) = self.settings.active_slot(button) else {
                return VoiceSessionEffect::None;
            };
            self.owner = Some(button);
            match self.latch.on_press(now) {
                VoiceGestureDecision::Open => VoiceSessionEffect::Begin {
                    button,
                    mode: slot.mode,
                },
                VoiceGestureDecision::Close => {
                    self.owner = None;
                    VoiceSessionEffect::End
                }
                VoiceGestureDecision::Latch | VoiceGestureDecision::Ignore => {
                    VoiceSessionEffect::None
                }
            }
        } else {
            if self.owner != Some(button) {
                return VoiceSessionEffect::None;
            }
            let latch_enabled = self
                .settings
                .active_slot(button)
                .map(|slot| slot.latch)
                .unwrap_or(false);
            match self.latch.on_release(now, latch_enabled) {
                VoiceGestureDecision::Close => {
                    self.owner = None;
                    VoiceSessionEffect::End
                }
                VoiceGestureDecision::Open
                | VoiceGestureDecision::Latch
                | VoiceGestureDecision::Ignore => VoiceSessionEffect::None,
            }
        }
    }

    pub fn handle_capture_event(&mut self, event: &VoiceCaptureEvent) -> bool {
        match event {
            VoiceCaptureEvent::Started => false,
            VoiceCaptureEvent::Saved { .. } | VoiceCaptureEvent::Discarded { .. } => self.reset(),
        }
    }

    pub fn handle_device_gone(&mut self) -> VoiceSessionEffect {
        if self.reset() {
            VoiceSessionEffect::End
        } else {
            VoiceSessionEffect::None
        }
    }

    pub fn reset(&mut self) -> bool {
        let had_owner = self.owner.take().is_some();
        self.latch.reset() || had_owner
    }

    pub fn cycle_mode(&mut self, requested: ButtonId) -> Option<(ButtonId, VoiceMode, bool)> {
        let target = self.resolve_cycle_target(requested)?;
        let ended = self.reset();
        let mode = self.settings.cycle_slot_mode(target)?;
        Some((target, mode, ended))
    }

    fn resolve_cycle_target(&self, requested: ButtonId) -> Option<ButtonId> {
        if self.settings.active_slot(requested).is_some() {
            return Some(requested);
        }
        if let Some(active) = self.owner
            && self.settings.active_slot(active).is_some()
        {
            return Some(active);
        }
        if self.settings.active_slot(ButtonId::Mic).is_some() {
            return Some(ButtonId::Mic);
        }
        self.settings
            .voice_slots
            .iter()
            .find(|(_, slot)| slot.enabled)
            .map(|(button, _)| *button)
    }

    pub fn slot(&self, button: ButtonId) -> Option<VoiceSlotSettings> {
        self.settings.voice_slots.get(&button).copied()
    }
}

impl Engine {
    pub(crate) fn sync_voice_worker(&self) {
        if let Some(voice) = &self.voice_capture {
            voice.update_config(&self.settings.voice_capture);
            voice.update_routing(build_routing(
                &self.settings,
                self.vmic_tx.clone(),
                self.asr_tx.clone(),
            ));
        }
    }

    pub(crate) fn reconcile_vmic(&mut self) {
        if self.settings.virtual_mic.enabled {
            if self.vmic.is_some() {
                return;
            }
            match VirtualMic::start(&self.settings.virtual_mic) {
                Ok(vmic) => {
                    let source_name = vmic.source_name().to_string();
                    self.vmic_tx = Some(vmic.sender());
                    self.vmic = Some(vmic);
                    self.emit(EngineEvent::VirtualMicStatus(VirtualMicStatus::Running {
                        source_name,
                    }));
                }
                Err(err) => {
                    self.vmic_tx = None;
                    let msg = err.to_string();
                    self.report_error(format!("虚拟麦克风启动失败: {msg}"));
                    self.emit(EngineEvent::VirtualMicStatus(VirtualMicStatus::Failed(msg)));
                }
            }
        } else if let Some(mut vmic) = self.vmic.take() {
            vmic.stop();
            self.vmic_tx = None;
            self.emit(EngineEvent::VirtualMicStatus(VirtualMicStatus::Disabled));
        }
    }

    pub(crate) fn apply_settings(&mut self, mut settings: SettingsDoc) {
        settings.normalize();
        let effect = self.voice_session.update_settings(settings.clone());
        self.settings = settings;
        self.reconcile_vmic();
        self.sync_asr_settings();
        self.sync_voice_worker();
        self.apply_voice_effect(effect);
    }

    pub(crate) fn handle_button_edge(&mut self, button: ButtonId, pressed: bool, now: Instant) {
        if pressed
            && !self.router.has_any_binding(button)
            && self.settings.active_slot(button).is_none()
        {
            self.emit(EngineEvent::ActionExecuted {
                button,
                label: format!("{}（未绑定）", button.label()),
            });
        }
        if !pressed {
            self.release_button(button);
        }
        let prev_voice_state = self.voice_session.state();
        let voice_effect = self.voice_session.handle_edge(button, pressed, now);
        let next_voice_state = self.voice_session.state();
        self.apply_voice_effect(voice_effect);
        if voice_effect == VoiceSessionEffect::None {
            // The remote stops its physical HTT stream on button release; a
            // latched tap must reopen the mic so audio keeps flowing.
            if !pressed && matches!(next_voice_state, VoiceSessionState::Latched { .. }) {
                if let Some(voice) = &self.voice_capture {
                    let _ = voice.sender().send(WorkerMsg::SetLatched(true));
                }
                if let Some(bridge) = &self.voice_bridge {
                    bridge.open_mic();
                }
            }
            if next_voice_state != prev_voice_state {
                self.emit(EngineEvent::VoiceSessionState(next_voice_state));
            }
        }
        let effects = if pressed {
            self.gesture.press(button, &self.router, now)
        } else {
            self.gesture.release(button, now)
        };
        self.apply_effects(effects);
    }

    pub(crate) fn apply_voice_effect(&mut self, effect: VoiceSessionEffect) {
        match effect {
            VoiceSessionEffect::Begin { button, mode } => {
                if let Some(voice) = &self.voice_capture {
                    let _ = voice
                        .sender()
                        .send(WorkerMsg::BeginSession { button, mode });
                }
                self.emit(EngineEvent::VoiceSessionState(self.voice_session.state()));
            }
            VoiceSessionEffect::End => {
                if let Some(voice) = &self.voice_capture {
                    let _ = voice.sender().send(WorkerMsg::EndOfSpeech);
                }
                if let Some(bridge) = &self.voice_bridge {
                    bridge.close_mic();
                }
                self.emit(EngineEvent::VoiceSessionState(VoiceSessionState::Idle));
            }
            VoiceSessionEffect::None => {}
        }
    }

    pub(crate) fn handle_voice_capture_event(&mut self, event: VoiceCaptureEvent) {
        if self.voice_session.handle_capture_event(&event) {
            if let Some(bridge) = &self.voice_bridge {
                bridge.close_mic();
            }
            self.emit(EngineEvent::VoiceSessionState(VoiceSessionState::Idle));
        }
        self.emit(EngineEvent::VoiceCapture(event));
    }

    pub(crate) fn handle_voice_device_gone(&mut self) {
        let effect = self.voice_session.handle_device_gone();
        self.apply_voice_effect(effect);
    }

    pub(crate) fn cycle_voice_mode(&mut self, button: ButtonId) {
        let Some((target, mode, ended)) = self.voice_session.cycle_mode(button) else {
            self.report_error("没有已启用的语音键，请先在「设置 → 语音槽位」中启用");
            return;
        };
        if ended {
            self.apply_voice_effect(VoiceSessionEffect::End);
        }
        self.settings = self.voice_session.settings().clone();
        if let Err(err) = self.store.save_settings(&self.settings) {
            self.report_error(format!("保存语音模式失败: {err}"));
        }
        self.sync_voice_worker();
        self.emit(EngineEvent::VoiceModeChanged {
            button: target,
            mode,
        });
        self.emit(EngineEvent::ActionExecuted {
            button,
            label: format!("语音模式切换为：{}", mode.label()),
        });
    }

    #[doc(hidden)]
    pub fn test_attach_voice_worker(
        &mut self,
        worker: sofadec_platform_linux::voice::CaptureHandle,
    ) {
        self.voice_capture = Some(worker);
        self.sync_voice_worker();
    }

    #[doc(hidden)]
    pub fn test_attach_voice_bridge(
        &mut self,
        bridge: sofadec_platform_linux::atvv_mic::VoiceBridgeHandle,
    ) {
        self.voice_bridge = Some(bridge);
    }

    #[doc(hidden)]
    pub fn test_attach_vmic(&mut self, vmic: VirtualMic) {
        self.vmic_tx = Some(vmic.sender());
        self.vmic = Some(vmic);
        self.sync_voice_worker();
    }

    #[doc(hidden)]
    pub fn test_button_edge(&mut self, button: ButtonId, pressed: bool, now: Instant) {
        self.handle_button_edge(button, pressed, now);
    }

    #[doc(hidden)]
    pub fn test_update_settings(&mut self, settings: SettingsDoc) {
        self.apply_settings(settings);
    }

    #[doc(hidden)]
    pub fn test_capture_event(&mut self, event: VoiceCaptureEvent) {
        self.handle_voice_capture_event(event);
    }

    #[doc(hidden)]
    pub fn test_voice_session_state(&self) -> VoiceSessionState {
        self.voice_session.state()
    }
}
