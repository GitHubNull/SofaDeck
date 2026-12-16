use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use async_channel::Sender;
use gpui_kit::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use sofadec_core::{ButtonId, SettingsDoc};
use sofadec_engine::EngineEvent;
use sofadec_platform::{AutoLaunch, TrayCommand, TrayIcon, VoiceCaptureEvent};
use sofadec_platform_linux::autostart::XdgAutoLaunch;
use sofadec_platform_linux::single_instance::PrimaryInstance;
use sofadec_platform_linux::tray::spawn_tray_icon;
use sofadec_platform_linux::vmic::VirtualMicStatus;
use sofadec_platform_linux::x11_tray;

use crate::app::{DeckApp, LastRecording, RecordingOpener};

const STARTUP_HIDE_RETRIES: usize = 5;
const STARTUP_HIDE_RETRY_DELAY: Duration = Duration::from_millis(150);

pub(crate) fn x11_window_id(window: &Window) -> Option<u32> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Xcb(h) => Some(h.window.get()),
        RawWindowHandle::Xlib(h) => u32::try_from(h.window).ok(),
        _ => None,
    }
}

pub(crate) fn hide_window_to_tray(window: &Window) -> bool {
    let Some(id) = x11_window_id(window) else {
        tracing::warn!("window has no X11 handle; cannot hide to system tray");
        return false;
    };
    match x11_tray::hide_to_tray(id) {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!("failed to hide window to system tray: {e}");
            false
        }
    }
}

pub(crate) fn activate_main_window(window_handle: AnyWindowHandle, cx: &mut App) {
    let _ = window_handle.update(cx, |_, window, _| {
        if let Some(id) = x11_window_id(window)
            && let Err(e) = x11_tray::restore_from_tray(id)
        {
            tracing::warn!("failed to restore window from system tray: {e}");
        }
        window.activate_window();
        window.request_attention();
        window.refresh();
    });
    cx.activate(true);
}

pub(crate) fn init_autolaunch() -> Option<XdgAutoLaunch> {
    match XdgAutoLaunch::for_current_exe() {
        Ok(al) => Some(al),
        Err(e) => {
            tracing::warn!("autolaunch unavailable: {e}");
            None
        }
    }
}

pub(crate) fn reconcile_autolaunch(settings: &mut SettingsDoc, autolaunch: Option<&XdgAutoLaunch>) {
    if let Some(al) = autolaunch {
        let actual = al.is_enabled();
        if settings.autolaunch.enabled != actual {
            settings.autolaunch.enabled = actual;
        }
    }
}

pub(crate) fn spawn_tray(
    window_handle: AnyWindowHandle,
    cx: &mut Context<DeckApp>,
) -> Option<Box<dyn TrayIcon>> {
    let (tx, rx): (Sender<TrayCommand>, _) = async_channel::bounded(16);
    match spawn_tray_icon(move |cmd| {
        let _ = tx.try_send(cmd);
    }) {
        Ok(tray) => {
            cx.spawn(async move |this, cx| {
                while let Ok(cmd) = rx.recv().await {
                    let alive = this.update(cx, |this, cx| match cmd {
                        TrayCommand::ShowWindow => {
                            this.cancel_startup_hide();
                            activate_main_window(window_handle, cx);
                        }
                        TrayCommand::Quit => {
                            this.shutdown_background();
                            cx.quit();
                        }
                    });
                    if alive.is_err() {
                        break;
                    }
                }
            })
            .detach();
            Some(tray)
        }
        Err(e) => {
            tracing::warn!("system tray unavailable: {e}");
            None
        }
    }
}

impl DeckApp {
    pub fn attach_single_instance(&mut self, primary: PrimaryInstance, cx: &mut Context<Self>) {
        let Some(window_handle) = self.window_handle else {
            return;
        };
        let rx = primary.events();
        self.single_instance = Some(primary);
        cx.spawn(async move |this, cx| {
            while rx.recv().await.is_ok() {
                let alive = this.update(cx, |this, cx| {
                    this.cancel_startup_hide();
                    activate_main_window(window_handle, cx);
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub(crate) fn cancel_startup_hide(&mut self) {
        if let Some(cancel) = &self.startup_hide_cancel {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    pub(crate) fn start_hidden_in_tray(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cancel = Arc::new(AtomicBool::new(false));
        self.startup_hide_cancel = Some(cancel.clone());
        let first_frame = cancel.clone();
        window.on_next_frame(move |window, _| {
            if !first_frame.load(Ordering::Relaxed) {
                let _ = hide_window_to_tray(window);
            }
        });
        let retry_cancel = cancel;
        cx.spawn(async move |this, cx| {
            for _ in 0..STARTUP_HIDE_RETRIES {
                cx.background_executor()
                    .timer(STARTUP_HIDE_RETRY_DELAY)
                    .await;
                if retry_cancel.load(Ordering::Relaxed) {
                    break;
                }
                let alive = this.update(cx, |this, cx| {
                    if retry_cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    if let Some(handle) = this.window_handle
                        && let Err(e) = handle.update(cx, |_, window, _| {
                            let _ = hide_window_to_tray(window);
                        })
                    {
                        tracing::warn!("startup hide retry failed: {e}");
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    #[doc(hidden)]
    pub fn on_engine_event(&mut self, ev: EngineEvent) {
        match ev {
            EngineEvent::DeviceConnected(id) => {
                if !self.devices.iter().any(|d| d.path == id.path) {
                    self.devices.push(id);
                }
                self.errors.retain(|e| !e.contains("无权访问"));
            }
            EngineEvent::DeviceLost(path) => {
                self.devices.retain(|d| d.path != path);
                if self.devices.is_empty() {
                    self.battery_level = None;
                }
            }
            EngineEvent::ProfileSwitched { name } => {
                self.active_profile = name;
            }
            EngineEvent::WindowChanged(win) => {
                self.set_current_window(win);
            }
            EngineEvent::ActionExecuted { button, label } => {
                self.selected_button = button;
                self.last_action = Some(label);
            }
            EngineEvent::VoiceCapture(event) => match event {
                VoiceCaptureEvent::Started => {
                    self.recording_active = true;
                }
                VoiceCaptureEvent::Saved { path, duration_ms } => {
                    self.recording_active = false;
                    self.last_recording = Some(LastRecording { path, duration_ms });
                }
                VoiceCaptureEvent::Discarded { reason } => {
                    self.recording_active = false;
                    if !reason.is_empty() {
                        self.errors.push(format!("语音录制未保存: {reason}"));
                    }
                }
            },
            EngineEvent::VoiceSessionState(state) => {
                self.voice_session_state = state;
            }
            EngineEvent::VoiceModeChanged { button, mode } => {
                if let Some(store) = &self.store
                    && let Ok(settings) = store.load_settings()
                {
                    self.settings = settings;
                }
                self.pending_toast = Some(format!("{}：已切换为{}", button.label(), mode.label()));
            }
            EngineEvent::VirtualMicStatus(status) => {
                if matches!(status, VirtualMicStatus::Failed(_)) {
                    self.settings.virtual_mic.enabled = false;
                    if let Some(store) = &self.store {
                        let _ = store.save_settings(&self.settings);
                    }
                }
                self.virtual_mic_status = status;
            }
            EngineEvent::AsrText { text, injected, .. } => {
                if !text.is_empty() {
                    if !injected {
                        self.pending_toast = Some(format!("识别结果：{text}"));
                    }
                    self.last_asr_text = Some(text);
                }
            }
            EngineEvent::BatteryLevel(level) => {
                self.battery_level = level;
            }
            EngineEvent::Error(msg) => {
                if !self.errors.contains(&msg) {
                    self.errors.push(msg);
                }
            }
            EngineEvent::Ready => {
                self.engine_ready = true;
                self.errors.clear();
            }
        }
    }

    pub fn open_last_recording(&self) {
        if let (Some(recording), Some(opener)) = (&self.last_recording, &self.recording_opener) {
            opener(&recording.path);
        }
    }

    #[doc(hidden)]
    pub fn set_recording_opener(&mut self, opener: RecordingOpener) {
        self.recording_opener = Some(opener);
    }

    #[doc(hidden)]
    pub fn pending_toast_for_test(&self) -> Option<&str> {
        self.pending_toast.as_deref()
    }

    pub fn set_tray_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.tray.enabled = enabled;
        if !enabled {
            if let Some(tray) = self.tray.take() {
                tray.shutdown();
            }
        } else if self.tray.is_none()
            && let Some(handle) = self.window_handle
        {
            self.tray = spawn_tray(handle, cx);
        }
        self.persist_settings(cx);
    }

    pub fn set_close_to_tray(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.tray.close_to_tray = enabled;
        self.persist_settings(cx);
    }

    pub fn set_autolaunch_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if let Some(al) = &self.autolaunch {
            let res = if enabled { al.enable() } else { al.disable() };
            if let Err(e) = res {
                self.errors.push(format!("设置开机自启失败: {e}"));
                self.settings.autolaunch.enabled = al.is_enabled();
                self.persist_settings(cx);
                return;
            }
        }
        self.settings.autolaunch.enabled = enabled;
        self.persist_settings(cx);
    }

    pub fn set_voice_capture_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.set_voice_slot_enabled(ButtonId::Mic, enabled, cx);
    }

    pub fn handle_close_request(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> bool {
        if !self.quitting
            && self.settings.tray.enabled
            && self.settings.tray.close_to_tray
            && self.tray.is_some()
            && hide_window_to_tray(window)
        {
            return false;
        }
        self.shutdown_background();
        true
    }

    pub fn shutdown_background(&mut self) {
        self.quitting = true;
        if let Some(cancel) = self.asr_download_cancel.take() {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(cancel) = self.update_download_cancel.take() {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.single_instance.take();
        if let Some(engine) = self.engine.take() {
            engine.shutdown();
        }
        if let Some(tray) = self.tray.take() {
            tray.shutdown();
        }
    }

    pub(crate) fn persist_settings(&mut self, cx: &mut Context<Self>) {
        if let Some(store) = &self.store
            && let Err(e) = store.save_settings(&self.settings)
        {
            self.errors.push(format!("保存通用设置失败: {e}"));
        }
        cx.notify();
    }
}
