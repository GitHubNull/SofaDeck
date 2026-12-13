use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Instant;

use async_channel::Sender;
use sofadec_core::{
    AppProfilesDoc, ButtonId, ConfigStore, GestureEffect, GestureEngine, KeyBindingsDoc, Router,
    SettingsDoc,
};
use sofadec_platform::{
    ActiveWindowTracker, DeviceIdentity, InputInjector, InputSource, KeyState, PlatformError,
    RawKeyEvent, VoiceCapture, VoiceCaptureEvent, WindowIdentity,
};
use sofadec_platform_linux::EvdevSource;
use sofadec_platform_linux::atvv::VoiceKeyEvent;
use sofadec_platform_linux::voice::{CaptureHandle, WorkerMsg};
use sofadec_platform_linux::{
    KeycodeTable, UinputSink, X11WindowTracker, find_remote_nodes, watch_input_nodes,
};

use crate::executor::ActionExecutor;
use crate::voice::start_voice_pipeline;

const UDEV_ACL_RETRY_INTERVAL: std::time::Duration = std::time::Duration::from_millis(25);
const UDEV_ACL_MAX_RETRIES: u32 = 20;

#[doc(hidden)]
pub fn retry_permission_denied<T>(
    stop: &AtomicBool,
    mut f: impl FnMut() -> Result<T, PlatformError>,
) -> Result<T, PlatformError> {
    let mut retries = 0;
    loop {
        match f() {
            Err(PlatformError::PermissionDenied(_))
                if retries < UDEV_ACL_MAX_RETRIES && !stop.load(Ordering::Relaxed) =>
            {
                retries += 1;
                std::thread::sleep(UDEV_ACL_RETRY_INTERVAL);
            }
            result => return result,
        }
    }
}

#[derive(Debug, Clone)]
pub enum EngineEvent {
    DeviceConnected(DeviceIdentity),
    DeviceLost(String),
    ProfileSwitched { name: Option<String> },
    WindowChanged(Option<WindowIdentity>),
    ActionExecuted { button: ButtonId, label: String },
    VoiceCapture(VoiceCaptureEvent),
    Error(String),
    Ready,
}

#[derive(Debug)]
pub enum EngineCommand {
    Reload,
    Reconnect,
    UpdateConfig {
        bindings: KeyBindingsDoc,
        profiles: AppProfilesDoc,
    },
    UpdateSettings(SettingsDoc),
    Shutdown,
}

pub struct EngineHandle {
    pub events: async_channel::Receiver<EngineEvent>,
    pub commands: mpsc::Sender<EngineCommand>,
    pub join: std::thread::JoinHandle<()>,
}

impl EngineHandle {
    pub fn shutdown(self) {
        let _ = self.commands.send(EngineCommand::Shutdown);
        let _ = self.join.join();
    }
}

pub fn spawn_linux_engine(store: ConfigStore) -> Result<EngineHandle, PlatformError> {
    let sink = UinputSink::new()?;
    let (ev_tx, ev_rx) = async_channel::bounded(256);
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let join = std::thread::Builder::new()
        .name("sofadec-engine".into())
        .spawn(move || {
            let mut engine = Engine::new(store, Box::new(sink), cmd_rx, ev_tx);
            engine.run();
        })
        .map_err(|e| PlatformError::Other(e.to_string()))?;
    Ok(EngineHandle {
        events: ev_rx,
        commands: cmd_tx,
        join,
    })
}

enum InternalEvent {
    Hotplug,
    Raw { path: PathBuf, event: RawKeyEvent },
    DeviceGone(PathBuf),
    WindowChanged(Option<WindowIdentity>),
    Voice(VoiceKeyEvent),
    VoiceCapture(VoiceCaptureEvent),
}

pub struct Engine {
    store: ConfigStore,
    router: Router,
    gesture: GestureEngine,
    executor: ActionExecutor<Box<dyn InputInjector>>,
    table: KeycodeTable,
    cmd_rx: mpsc::Receiver<EngineCommand>,
    ev_tx: Sender<EngineEvent>,
    internal_tx: mpsc::Sender<InternalEvent>,
    internal_rx: mpsc::Receiver<InternalEvent>,
    stop_flag: Arc<AtomicBool>,
    open_paths: HashMap<PathBuf, u64>,
    next_device_id: u64,
    voice_capture: Option<CaptureHandle>,
}

impl Engine {
    pub fn new(
        store: ConfigStore,
        injector: Box<dyn InputInjector>,
        cmd_rx: mpsc::Receiver<EngineCommand>,
        ev_tx: Sender<EngineEvent>,
    ) -> Self {
        let bindings = store.load_key_bindings().unwrap_or_default();
        let profiles = store.load_profiles().unwrap_or_default();
        let overrides = store.load_keycode_overrides();
        let (internal_tx, internal_rx) = mpsc::channel();
        Self {
            store,
            router: Router::new(bindings, profiles),
            gesture: GestureEngine::new(),
            executor: ActionExecutor::new(injector),
            table: KeycodeTable::with_overrides(&overrides),
            cmd_rx,
            ev_tx,
            internal_tx,
            internal_rx,
            stop_flag: Arc::new(AtomicBool::new(false)),
            open_paths: HashMap::new(),
            next_device_id: 0,
            voice_capture: None,
        }
    }

    fn emit(&self, event: EngineEvent) {
        let _ = self.ev_tx.try_send(event);
    }

    fn report_error(&self, msg: impl Into<String>) {
        let msg = msg.into();
        tracing::warn!("{msg}");
        self.emit(EngineEvent::Error(msg));
    }

    fn release_all(&mut self) {
        for effect in self.gesture.reset() {
            if let GestureEffect::HoldEnd(_, action) = effect {
                let _ = self.executor.hold_end(&action);
            }
        }
    }

    fn apply_effects(&mut self, effects: Vec<GestureEffect>) {
        for effect in effects {
            let result = match effect {
                GestureEffect::Trigger(button, trigger) => {
                    if let Some(action) = self.router.action_for(button, trigger) {
                        let label = action.label();
                        let res = self.executor.execute_trigger(&action);
                        if res.is_ok() {
                            tracing::debug!("action executed: {label}");
                            self.emit(EngineEvent::ActionExecuted { button, label });
                        }
                        res
                    } else {
                        Ok(())
                    }
                }
                GestureEffect::HoldStart(button, action) => {
                    let label = action.label();
                    let res = self.executor.hold_start(&action);
                    if res.is_ok() {
                        tracing::debug!("action executed: {label}");
                        self.emit(EngineEvent::ActionExecuted { button, label });
                    }
                    res
                }
                GestureEffect::HoldEnd(_, action) => self.executor.hold_end(&action),
            };
            if let Err(e) = result {
                self.report_error(e.to_string());
            }
        }
    }

    fn emit_profile(&self) {
        let name = self.router.active_profile().map(|p| p.name.clone());
        self.emit(EngineEvent::ProfileSwitched { name });
    }

    fn reload_config(&mut self) {
        self.release_all();
        self.table = KeycodeTable::with_overrides(&self.store.load_keycode_overrides());
        match self.store.load_key_bindings() {
            Ok(bindings) => *self.router.global_mut() = bindings,
            Err(e) => self.report_error(format!("读取按键配置失败: {e}")),
        }
        match self.store.load_profiles() {
            Ok(profiles) => *self.router.profiles_mut() = profiles,
            Err(e) => self.report_error(format!("读取布局配置失败: {e}")),
        }
        match self.store.load_settings() {
            Ok(settings) => self.apply_settings(settings),
            Err(e) => self.report_error(format!("读取通用设置失败: {e}")),
        }
        self.emit_profile();
    }

    fn apply_settings(&self, settings: SettingsDoc) {
        if let Some(voice) = &self.voice_capture {
            voice.update_config(&settings.voice_capture);
        }
    }

    fn rescan_devices(&mut self) {
        // Newly created evdev nodes start as root:root 0600; udev grants the
        // uaccess ACL ~20ms after IN_CREATE, so wait briefly before failing.
        let nodes = match retry_permission_denied(&self.stop_flag, find_remote_nodes) {
            Ok(nodes) => nodes,
            Err(e) => {
                self.report_error(e.to_string());
                return;
            }
        };
        for (path, identity) in nodes {
            if self.open_paths.contains_key(&path) {
                continue;
            }
            match EvdevSource::open(&path, identity.clone()) {
                Ok(source) => {
                    self.next_device_id += 1;
                    let id = self.next_device_id;
                    self.open_paths.insert(path.clone(), id);
                    self.spawn_reader(path, source, id);
                    self.emit(EngineEvent::DeviceConnected(identity));
                }
                Err(PlatformError::DeviceGone(_)) => {}
                Err(e) => self.report_error(e.to_string()),
            }
        }
    }

    fn spawn_reader(&self, path: PathBuf, mut source: EvdevSource, device_id: u64) {
        let tx = self.internal_tx.clone();
        std::thread::Builder::new()
            .name(format!("sofadec-evdev-{device_id}"))
            .spawn(move || {
                loop {
                    match source.next_event() {
                        Ok(event) => {
                            if tx
                                .send(InternalEvent::Raw {
                                    path: path.clone(),
                                    event,
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                        Err(e) => {
                            tracing::info!("device {} stopped: {e}", path.display());
                            let _ = tx.send(InternalEvent::DeviceGone(path.clone()));
                            break;
                        }
                    }
                }
                source.release_grab();
            })
            .ok();
    }

    fn start_watchers(&mut self) {
        let stop = self.stop_flag.clone();
        let tx = self.internal_tx.clone();
        let voice_tx = self.internal_tx.clone();
        self.voice_capture = start_voice_pipeline(
            &self.store,
            stop,
            move |event| {
                let _ = tx.send(InternalEvent::Voice(event));
            },
            move |event| {
                let _ = voice_tx.send(InternalEvent::VoiceCapture(event));
            },
        );

        let stop = self.stop_flag.clone();
        let tx = self.internal_tx.clone();
        std::thread::Builder::new()
            .name("sofadec-hotplug".into())
            .spawn(move || {
                watch_input_nodes(stop, || {
                    let _ = tx.send(InternalEvent::Hotplug);
                });
            })
            .ok();

        let stop = self.stop_flag.clone();
        let tx = self.internal_tx.clone();
        std::thread::Builder::new()
            .name("sofadec-x11".into())
            .spawn(move || {
                let mut tracker = match X11WindowTracker::connect() {
                    Ok(t) => t,
                    Err(e) => {
                        tracing::info!("X11 tracker unavailable: {e}");
                        return;
                    }
                };
                let _ = tx.send(InternalEvent::WindowChanged(tracker.current()));
                while !stop.load(Ordering::Relaxed) {
                    match tracker.next_change() {
                        Some(win) => {
                            if tx.send(InternalEvent::WindowChanged(Some(win))).is_err() {
                                break;
                            }
                        }
                        None => break,
                    }
                }
            })
            .ok();
    }

    pub fn run(&mut self) {
        self.start_watchers();
        self.emit(EngineEvent::Ready);
        self.emit_profile();
        self.rescan_devices();

        'outer: loop {
            let timeout = self
                .gesture
                .next_deadline()
                .map(|deadline| deadline.saturating_duration_since(Instant::now()));

            let received = match timeout {
                Some(dur) => self.internal_rx.recv_timeout(dur).ok(),
                None => self
                    .internal_rx
                    .recv_timeout(std::time::Duration::from_millis(100))
                    .ok(),
            };

            let now = Instant::now();
            let effects = self.gesture.poll(now);
            self.apply_effects(effects);

            match received {
                Some(InternalEvent::Hotplug) => {
                    self.rescan_devices();
                }
                Some(InternalEvent::Raw { path, event }) => {
                    if let Some(button) = self.table.lookup(event.code) {
                        tracing::debug!(
                            "remote key button={button:?} code={} state={:?}",
                            event.code,
                            event.state
                        );
                        if event.state == KeyState::Pressed && !self.router.has_any_binding(button)
                        {
                            self.emit(EngineEvent::ActionExecuted {
                                button,
                                label: format!("{}（未绑定）", button.label()),
                            });
                        }
                        let now = event.at;
                        let effects = match event.state {
                            KeyState::Pressed => self.gesture.press(button, &self.router, now),
                            KeyState::Released => self.gesture.release(button, now),
                            KeyState::Repeat => Vec::new(),
                        };
                        self.apply_effects(effects);
                    } else if event.state == KeyState::Pressed {
                        tracing::info!(
                            "unmapped remote key code={} path={}",
                            event.code,
                            path.display()
                        );
                    }
                }
                Some(InternalEvent::DeviceGone(path)) => {
                    if self.open_paths.remove(&path).is_some() {
                        self.emit(EngineEvent::DeviceLost(path.display().to_string()));
                    }
                    self.release_all();
                }
                Some(InternalEvent::Voice(event)) => {
                    tracing::debug!("voice key via ATVV: {event:?}");
                    if event == VoiceKeyEvent::Pressed
                        && !self.router.has_any_binding(ButtonId::Mic)
                    {
                        self.emit(EngineEvent::ActionExecuted {
                            button: ButtonId::Mic,
                            label: format!("{}（未绑定）", ButtonId::Mic.label()),
                        });
                    }
                    let now = Instant::now();
                    let effects = match event {
                        VoiceKeyEvent::Pressed => {
                            self.gesture.press(ButtonId::Mic, &self.router, now)
                        }
                        VoiceKeyEvent::Released => {
                            if let Some(voice) = &self.voice_capture {
                                let _ = voice.sender().send(WorkerMsg::EndOfSpeech);
                            }
                            self.gesture.release(ButtonId::Mic, now)
                        }
                    };
                    self.apply_effects(effects);
                }
                Some(InternalEvent::VoiceCapture(event)) => {
                    self.emit(EngineEvent::VoiceCapture(event));
                }
                Some(InternalEvent::WindowChanged(win)) => {
                    self.emit(EngineEvent::WindowChanged(win.clone()));
                    if self.router.set_window(win) {
                        self.emit_profile();
                    }
                }
                None => {}
            }

            while let Ok(cmd) = self.cmd_rx.try_recv() {
                match cmd {
                    EngineCommand::Reload => self.reload_config(),
                    EngineCommand::Reconnect => {
                        self.release_all();
                        self.rescan_devices();
                    }
                    EngineCommand::UpdateConfig { bindings, profiles } => {
                        self.release_all();
                        *self.router.global_mut() = bindings;
                        *self.router.profiles_mut() = profiles;
                        self.emit_profile();
                    }
                    EngineCommand::UpdateSettings(settings) => self.apply_settings(settings),
                    EngineCommand::Shutdown => {
                        self.release_all();
                        self.stop_flag.store(true, Ordering::Relaxed);
                        if let Some(voice) = &self.voice_capture {
                            voice.shutdown();
                        }
                        break 'outer;
                    }
                }
            }
        }
    }
}
