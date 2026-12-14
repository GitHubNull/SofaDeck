use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Instant;

use async_channel::Sender;
use sofadec_core::{
    Action, AppProfilesDoc, ButtonId, ConfigStore, GestureEngine, KeyBindingsDoc, Router,
    SettingsDoc, VoiceMode,
};
use sofadec_platform::{
    ActiveWindowTracker, DesktopControl, DeviceIdentity, InputInjector, InputSource, KeyState,
    PlatformError, RawKeyEvent, TextInjector, VoiceCapture, VoiceCaptureEvent, WindowIdentity,
};
use sofadec_platform_linux::EvdevSource;
use sofadec_platform_linux::asr::{AsrHandle, AsrOutcome};
use sofadec_platform_linux::atvv::VoiceKeyEvent;
use sofadec_platform_linux::atvv_mic::VoiceBridgeHandle;
use sofadec_platform_linux::vmic::{VirtualMic, VirtualMicStatus};
use sofadec_platform_linux::voice::{CaptureHandle, PcmChunk, Utterance};
use sofadec_platform_linux::{
    KeycodeTable, UinputSink, X11DesktopControl, X11WindowTracker, find_remote_nodes,
    watch_input_nodes,
};

use crate::executor::ActionExecutor;
use crate::voice::start_voice_pipeline;
use crate::voice_session::{VoiceSessionCoordinator, VoiceSessionState};

const UDEV_ACL_RETRY_INTERVAL: std::time::Duration = std::time::Duration::from_millis(25);
const UDEV_ACL_MAX_RETRIES: u32 = 20;

#[doc(hidden)]
pub fn retry_permission_denied<T>(
    stop: &AtomicBool,
    mut f: impl FnMut() -> Result<T, PlatformError>,
) -> Result<T, PlatformError> {
    let mut retries = 0;
    loop {
        let retryable = retries < UDEV_ACL_MAX_RETRIES && !stop.load(Ordering::Relaxed);
        match f() {
            Err(PlatformError::PermissionDenied(_)) if retryable => {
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
    ProfileSwitched {
        name: Option<String>,
    },
    WindowChanged(Option<WindowIdentity>),
    ActionExecuted {
        button: ButtonId,
        label: String,
    },
    VoiceCapture(VoiceCaptureEvent),
    VoiceModeChanged {
        button: ButtonId,
        mode: VoiceMode,
    },
    VoiceSessionState(VoiceSessionState),
    VirtualMicStatus(VirtualMicStatus),
    BatteryLevel(Option<u8>),
    AsrText {
        button: Option<ButtonId>,
        text: String,
        injected: bool,
    },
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
            engine.set_desktop_factory(|| {
                X11DesktopControl::connect().map(|c| Box::new(c) as Box<dyn DesktopControl>)
            });
            engine.run();
        })
        .map_err(|e| PlatformError::Other(e.to_string()))?;
    Ok(EngineHandle {
        events: ev_rx,
        commands: cmd_tx,
        join,
    })
}

pub(crate) enum InternalEvent {
    Hotplug,
    Raw { path: PathBuf, event: RawKeyEvent },
    DeviceGone(PathBuf),
    WindowChanged(Option<WindowIdentity>),
    Voice(VoiceKeyEvent),
    VoiceCapture(VoiceCaptureEvent),
    BatteryLevel(Option<u8>),
    AsrCompleted(AsrOutcome),
}

pub struct Engine {
    pub(crate) store: ConfigStore,
    pub(crate) router: Router,
    pub(crate) gesture: GestureEngine,
    pub(crate) executor: ActionExecutor<Box<dyn InputInjector>>,
    table: KeycodeTable,
    cmd_rx: mpsc::Receiver<EngineCommand>,
    ev_tx: Sender<EngineEvent>,
    pub(crate) internal_tx: mpsc::Sender<InternalEvent>,
    internal_rx: mpsc::Receiver<InternalEvent>,
    stop_flag: Arc<AtomicBool>,
    open_paths: HashMap<PathBuf, u64>,
    next_device_id: u64,
    pub(crate) voice_capture: Option<CaptureHandle>,
    pub(crate) voice_bridge: Option<VoiceBridgeHandle>,
    pub(crate) long_holds: HashMap<ButtonId, Action>,
    pub(crate) settings: SettingsDoc,
    pub(crate) voice_session: VoiceSessionCoordinator,
    pub(crate) vmic_tx: Option<mpsc::SyncSender<PcmChunk>>,
    pub(crate) asr_tx: Option<mpsc::Sender<Utterance>>,
    pub(crate) vmic: Option<VirtualMic>,
    pub(crate) asr: Option<AsrHandle>,
    pub(crate) text_injector: Option<Box<dyn TextInjector>>,
    pub(crate) text_injector_failed: bool,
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
        let settings = store.load_settings().unwrap_or_default();
        let voice_session = VoiceSessionCoordinator::new(settings.clone());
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
            voice_bridge: None,
            long_holds: HashMap::new(),
            settings,
            voice_session,
            vmic_tx: None,
            asr_tx: None,
            vmic: None,
            asr: None,
            text_injector: None,
            text_injector_failed: false,
        }
    }

    #[doc(hidden)]
    pub fn set_voice_sinks(
        &mut self,
        vmic_tx: Option<mpsc::SyncSender<PcmChunk>>,
        asr_tx: Option<mpsc::Sender<Utterance>>,
    ) {
        self.vmic_tx = vmic_tx;
        self.asr_tx = asr_tx;
    }

    pub fn set_desktop_factory(
        &mut self,
        factory: impl FnMut() -> Result<Box<dyn DesktopControl>, PlatformError> + 'static,
    ) {
        self.executor.set_desktop_factory(factory);
    }

    pub(crate) fn emit(&self, event: EngineEvent) {
        let _ = self.ev_tx.try_send(event);
    }

    pub(crate) fn report_error(&self, msg: impl Into<String>) {
        let msg = msg.into();
        tracing::warn!("{msg}");
        self.emit(EngineEvent::Error(msg));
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
                            let ev = InternalEvent::Raw {
                                path: path.clone(),
                                event,
                            };
                            if tx.send(ev).is_err() {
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
        let battery_tx = self.internal_tx.clone();
        let (capture, bridge) = start_voice_pipeline(
            &self.store,
            stop,
            move |event| {
                let _ = tx.send(InternalEvent::Voice(event));
            },
            move |event| {
                let _ = voice_tx.send(InternalEvent::VoiceCapture(event));
            },
            move |level| {
                let _ = battery_tx.send(InternalEvent::BatteryLevel(level));
            },
        );
        self.voice_capture = capture;
        self.voice_bridge = Some(bridge);
        self.start_asr_pipeline();
        self.reconcile_vmic();
        self.sync_voice_worker();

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

    fn handle_internal_event(&mut self, ev: InternalEvent) {
        match ev {
            InternalEvent::Hotplug => {
                self.rescan_devices();
            }
            InternalEvent::Raw { path, event } => {
                if let Some(button) = self.table.lookup(event.code) {
                    tracing::debug!(
                        "remote key button={button:?} code={} state={:?}",
                        event.code,
                        event.state
                    );
                    match event.state {
                        KeyState::Pressed => {
                            self.handle_button_edge(button, true, event.at);
                        }
                        KeyState::Released => {
                            self.handle_button_edge(button, false, event.at);
                        }
                        KeyState::Repeat => {}
                    }
                } else if event.state == KeyState::Pressed {
                    tracing::info!(
                        "unmapped remote key code={} path={}",
                        event.code,
                        path.display()
                    );
                }
            }
            InternalEvent::DeviceGone(path) => {
                if self.open_paths.remove(&path).is_some() {
                    self.emit(EngineEvent::DeviceLost(path.display().to_string()));
                    self.emit(EngineEvent::BatteryLevel(None));
                }
                self.handle_voice_device_gone();
                self.release_all();
            }
            InternalEvent::BatteryLevel(level) => {
                self.emit(EngineEvent::BatteryLevel(level));
            }
            InternalEvent::Voice(event) => {
                tracing::debug!("voice key via ATVV: {event:?}");
                self.handle_button_edge(
                    ButtonId::Mic,
                    event == VoiceKeyEvent::Pressed,
                    Instant::now(),
                );
            }
            InternalEvent::VoiceCapture(event) => {
                self.handle_voice_capture_event(event);
            }
            InternalEvent::AsrCompleted(outcome) => {
                self.handle_asr_outcome(outcome);
            }
            InternalEvent::WindowChanged(win) => {
                self.emit(EngineEvent::WindowChanged(win.clone()));
                if self.router.set_window(win) {
                    self.emit_profile();
                }
            }
        }
    }

    #[doc(hidden)]
    pub fn test_pump_internal(&mut self) {
        while let Ok(ev) = self.internal_rx.try_recv() {
            self.handle_internal_event(ev);
        }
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

            if let Some(ev) = received {
                self.handle_internal_event(ev);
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
                        self.vmic.take();
                        self.asr.take();
                        self.text_injector.take();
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
