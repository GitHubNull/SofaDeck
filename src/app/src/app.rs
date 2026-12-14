use gpui_kit::component::select::{SearchableVec, SelectEvent, SelectState};
use gpui_kit::component::{ActiveTheme, IndexPath, WindowExt};
use gpui_kit::*;
use sofadec_core::{
    AppProfile, AppProfilesDoc, ButtonId, ConfigStore, KeyBindingsDoc, Router, SettingsDoc,
};
use sofadec_engine::{EngineCommand, EngineHandle, spawn_linux_engine};
use sofadec_platform::{ActiveWindowTracker, DeviceIdentity, TrayIcon, WindowIdentity};
use sofadec_platform_linux::autostart::XdgAutoLaunch;
use sofadec_platform_linux::single_instance::PrimaryInstance;

use crate::pages;
use crate::runtime::{init_autolaunch, reconcile_autolaunch, spawn_tray};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditingScope {
    Global,
    Profile(usize),
}

#[doc(hidden)]
pub type RecordingOpener = Box<dyn Fn(&std::path::Path)>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastRecording {
    pub path: std::path::PathBuf,
    pub duration_ms: u64,
}

impl std::fmt::Display for LastRecording {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}（{:.1} 秒）",
            self.path.display(),
            self.duration_ms as f64 / 1000.0
        )
    }
}

pub struct DeckApp {
    pub store: Option<ConfigStore>,
    pub bindings: KeyBindingsDoc,
    pub profiles: AppProfilesDoc,
    pub settings: SettingsDoc,
    pub engine: Option<EngineHandle>,
    pub engine_ready: bool,
    pub devices: Vec<DeviceIdentity>,
    pub active_profile: Option<String>,
    pub current_window: Option<WindowIdentity>,
    pub last_external_window: Option<WindowIdentity>,
    pub last_action: Option<String>,
    pub recording_active: bool,
    pub voice_session_state: sofadec_engine::VoiceSessionState,
    pub last_recording: Option<LastRecording>,
    pub errors: Vec<String>,
    pub import_export_status: Option<String>,
    pub(crate) pending_voice_mode_toast: Option<String>,
    pub tab: usize,
    pub scope: EditingScope,
    pub selected_button: ButtonId,
    pub scroll: ScrollHandle,
    pub scope_select: Entity<SelectState<SearchableVec<String>>>,
    pub(crate) tray: Option<Box<dyn TrayIcon>>,
    pub(crate) autolaunch: Option<XdgAutoLaunch>,
    pub(crate) single_instance: Option<PrimaryInstance>,
    pub(crate) window_handle: Option<AnyWindowHandle>,
    pub(crate) recording_opener: Option<RecordingOpener>,
    pub(crate) quitting: bool,
}

impl DeckApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new_with_options(window, cx, false)
    }

    pub fn new_with_options(
        window: &mut Window,
        cx: &mut Context<Self>,
        start_minimized: bool,
    ) -> Self {
        Self::build(
            window,
            cx,
            ConfigStore::user_default().ok(),
            true,
            start_minimized,
        )
    }

    pub fn with_store(
        window: &mut Window,
        cx: &mut Context<Self>,
        store: Option<ConfigStore>,
        start_engine: bool,
    ) -> Self {
        Self::build(window, cx, store, start_engine, false)
    }

    fn build(
        window: &mut Window,
        cx: &mut Context<Self>,
        store: Option<ConfigStore>,
        start_engine: bool,
        start_minimized: bool,
    ) -> Self {
        let (bindings, profiles) = match &store {
            Some(store) => (
                store.load_key_bindings().unwrap_or_default(),
                store.load_profiles().unwrap_or_default(),
            ),
            None => (KeyBindingsDoc::default(), AppProfilesDoc::default()),
        };
        let mut settings = store
            .as_ref()
            .and_then(|s| s.load_settings().ok())
            .unwrap_or_default();

        let scopes = scope_items(&profiles.profiles);
        let scope_select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(scopes),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        cx.subscribe(
            &scope_select,
            |this, _, ev: &SelectEvent<SearchableVec<String>>, cx| {
                if let SelectEvent::Confirm(Some(label)) = ev {
                    let profiles = this.profiles.profiles.clone();
                    this.scope = match scope_items(&profiles).iter().position(|l| l == label) {
                        Some(0) | None => EditingScope::Global,
                        Some(ix) => EditingScope::Profile(ix - 1),
                    };
                    cx.notify();
                }
            },
        )
        .detach();

        let autolaunch = if start_engine {
            init_autolaunch()
        } else {
            None
        };
        if start_engine {
            reconcile_autolaunch(&mut settings, autolaunch.as_ref());
            if let Some(store) = &store {
                let _ = store.save_settings(&settings);
            }
        }
        let window_handle = start_engine.then(|| window.window_handle());
        let recording_opener = start_engine.then(|| {
            Box::new(|path: &std::path::Path| {
                sofadec_platform_linux::opener::show_recording_in_folder(path);
            }) as RecordingOpener
        });

        let mut app = Self {
            store,
            bindings,
            profiles,
            settings,
            engine: None,
            engine_ready: false,
            devices: Vec::new(),
            active_profile: None,
            current_window: None,
            last_external_window: None,
            last_action: None,
            recording_active: false,
            voice_session_state: sofadec_engine::VoiceSessionState::Idle,
            last_recording: None,
            errors: Vec::new(),
            import_export_status: None,
            pending_voice_mode_toast: None,
            tab: 0,
            scope: EditingScope::Global,
            selected_button: ButtonId::Ok,
            scroll: ScrollHandle::new(),
            scope_select,
            tray: None,
            autolaunch,
            single_instance: None,
            window_handle,
            recording_opener,
            quitting: false,
        };

        if start_engine {
            app.start_engine(cx);
            app.start_window_fallback(cx);
            if app.settings.tray.enabled
                && let Some(handle) = app.window_handle
            {
                app.tray = spawn_tray(handle, cx);
            }
            if start_minimized {
                window.on_next_frame(|window, _| window.minimize_window());
            }
        }
        app
    }

    fn start_engine(&mut self, cx: &mut Context<Self>) {
        let Some(store) = &self.store else {
            self.errors
                .push("无法定位用户配置目录（XDG_CONFIG_HOME / HOME）".into());
            return;
        };
        match spawn_linux_engine(store.clone()) {
            Ok(handle) => {
                let events = handle.events.clone();
                self.engine = Some(handle);
                cx.spawn(async move |this, cx| {
                    while let Ok(ev) = events.recv().await {
                        if this
                            .update(cx, |this, cx| {
                                this.on_engine_event(ev);
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                })
                .detach();
            }
            Err(e) => {
                self.errors
                    .push(format!("引擎启动失败（将仅提供配置编辑）: {e}"));
            }
        }
    }

    fn start_window_fallback(&mut self, cx: &mut Context<Self>) {
        let Some(store) = &self.store else { return };
        let is_engine_running = self.engine.is_some();
        if is_engine_running {
            return;
        }
        let (tx, rx) = async_channel::bounded(64);
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let store = store.clone();
        std::thread::Builder::new()
            .name("sofadec-ui-x11".into())
            .spawn(move || {
                let _ = store;
                let mut tracker = match sofadec_platform_linux::X11WindowTracker::connect() {
                    Ok(t) => t,
                    Err(_) => return,
                };
                let _ = tx.send_blocking(tracker.current());
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    match tracker.next_change() {
                        Some(win) => {
                            if tx.send_blocking(Some(win)).is_err() {
                                break;
                            }
                        }
                        None => break,
                    }
                }
            })
            .ok();
        cx.spawn(async move |this, cx| {
            while let Ok(win) = rx.recv().await {
                if this
                    .update(cx, |this, cx| {
                        this.set_current_window(win);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(store) = &self.store {
            if let Err(e) = store.save_key_bindings(&self.bindings) {
                self.errors.push(format!("保存按键映射失败: {e}"));
            }
            if let Err(e) = store.save_profiles(&self.profiles) {
                self.errors.push(format!("保存布局失败: {e}"));
            }
        }
        if let Some(engine) = &self.engine {
            let _ = engine.commands.send(EngineCommand::UpdateConfig {
                bindings: self.bindings.clone(),
                profiles: self.profiles.clone(),
            });
        }
        self.refresh_scope_select(window, cx);
        cx.notify();
    }

    pub fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(store) = &self.store {
            if let Ok(b) = store.load_key_bindings() {
                self.bindings = b;
            }
            if let Ok(p) = store.load_profiles() {
                self.profiles = p;
            }
            if let Ok(mut s) = store.load_settings() {
                reconcile_autolaunch(&mut s, self.autolaunch.as_ref());
                self.settings = s;
            }
        }
        if let Some(engine) = &self.engine {
            let _ = engine.commands.send(EngineCommand::Reload);
        }
        self.refresh_scope_select(window, cx);
        cx.notify();
    }

    pub fn reconnect(&mut self) {
        if let Some(engine) = &self.engine {
            let _ = engine.commands.send(EngineCommand::Reconnect);
        }
    }

    pub fn set_current_window(&mut self, win: Option<WindowIdentity>) {
        if let Some(w) = &win {
            if w.process != "sofadec-app" {
                self.last_external_window = Some(w.clone());
            }
        }
        self.current_window = win;
    }

    pub fn active_router(&self) -> Router {
        let mut router = Router::new(self.bindings.clone(), self.profiles.clone());
        router.set_window(self.current_window.clone());
        router
    }

    pub fn refresh_scope_select(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let items = scope_items(&self.profiles.profiles);
        let selected = match self.scope {
            EditingScope::Global => 0,
            EditingScope::Profile(ix) if ix < self.profiles.profiles.len() => ix + 1,
            EditingScope::Profile(_) => {
                self.scope = EditingScope::Global;
                0
            }
        };
        self.scope_select.update(cx, |state, cx| {
            state.set_items(SearchableVec::new(items), window, cx);
            state.set_selected_index(Some(IndexPath::new(selected)), window, cx);
        });
    }

    fn render_device_status(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let connected = !self.devices.is_empty();
        let color = if connected { theme.green } else { theme.yellow };
        let status = if !self.engine.is_some() {
            "引擎未运行"
        } else if connected {
            "遥控器已连接（独占捕获中）"
        } else {
            "等待遥控器连接"
        };
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().w(px(8.)).h(px(8.)).rounded_full().bg(color))
            .child(div().text_sm().child(status))
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!(
                        "当前布局: {}",
                        self.active_profile.as_deref().unwrap_or("全局默认")
                    )),
            )
    }

    fn render_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.tab {
            0 => pages::device::render(self, cx).into_any_element(),
            1 => pages::buttons::render(self, window, cx).into_any_element(),
            2 => pages::profiles::render(self, cx).into_any_element(),
            3 => pages::settings::render(self, cx).into_any_element(),
            _ => pages::about::render(self, cx).into_any_element(),
        }
    }
}

pub fn scope_items(profiles: &[AppProfile]) -> Vec<String> {
    let mut items = vec!["全局默认".to_string()];
    items.extend(profiles.iter().map(|p| format!("布局: {}", p.name)));
    items
}

impl Render for DeckApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(msg) = self.pending_voice_mode_toast.take() {
            window.push_notification(
                gpui_kit::component::notification::Notification::new()
                    .message(msg)
                    .with_type(gpui_kit::component::notification::NotificationType::Info)
                    .placement(gpui_kit::Anchor::BottomRight),
                cx,
            );
        }
        let theme = cx.theme().clone();
        let content = self.render_page(window, cx);
        let theme_colors = theme.colors;

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme_colors.background)
            .text_color(theme_colors.foreground)
            .child(
                div()
                    .px_4()
                    .py_2()
                    .border_b_1()
                    .border_color(theme_colors.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_6()
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_lg()
                                    .text_color(theme_colors.primary)
                                    .child("SofaDeck"),
                            )
                            .child(
                                component::tab::TabBar::new("main-tabs")
                                    .underline()
                                    .selected_index(self.tab)
                                    .children([
                                        component::tab::Tab::new()
                                            .label("设备")
                                            .debug_selector(|| "tab-device".into()),
                                        component::tab::Tab::new()
                                            .label("按键映射")
                                            .debug_selector(|| "tab-buttons".into()),
                                        component::tab::Tab::new()
                                            .label("应用布局")
                                            .debug_selector(|| "tab-profiles".into()),
                                        component::tab::Tab::new()
                                            .label("设置")
                                            .debug_selector(|| "tab-settings".into()),
                                        component::tab::Tab::new()
                                            .label("关于")
                                            .debug_selector(|| "tab-about".into()),
                                    ])
                                    .on_click(cx.listener(|this, ix: &usize, _, cx| {
                                        this.tab = *ix;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(self.render_device_status(cx)),
            )
            .child(
                div().flex_1().overflow_hidden().child(
                    div()
                        .id("page-scroll")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .child(content),
                ),
            )
    }
}

impl Drop for DeckApp {
    fn drop(&mut self) {
        self.shutdown_background();
    }
}
