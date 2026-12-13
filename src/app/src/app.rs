use gpui_kit::component::select::{SearchableVec, SelectEvent, SelectState};
use gpui_kit::component::{ActiveTheme, IndexPath};
use gpui_kit::*;
use sofadec_core::{AppProfile, AppProfilesDoc, ButtonId, ConfigStore, KeyBindingsDoc, Router};
use sofadec_engine::{EngineCommand, EngineEvent, EngineHandle, spawn_linux_engine};
use sofadec_platform::{ActiveWindowTracker, DeviceIdentity, WindowIdentity};

use crate::pages;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditingScope {
    Global,
    Profile(usize),
}

pub struct DeckApp {
    pub store: Option<ConfigStore>,
    pub bindings: KeyBindingsDoc,
    pub profiles: AppProfilesDoc,
    pub engine: Option<EngineHandle>,
    pub engine_ready: bool,
    pub devices: Vec<DeviceIdentity>,
    pub active_profile: Option<String>,
    pub current_window: Option<WindowIdentity>,
    pub last_external_window: Option<WindowIdentity>,
    pub last_action: Option<String>,
    pub errors: Vec<String>,
    pub tab: usize,
    pub scope: EditingScope,
    pub selected_button: ButtonId,
    pub scroll: ScrollHandle,
    pub scope_select: Entity<SelectState<SearchableVec<String>>>,
}

impl DeckApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_store(window, cx, ConfigStore::user_default().ok(), true)
    }

    pub fn with_store(
        window: &mut Window,
        cx: &mut Context<Self>,
        store: Option<ConfigStore>,
        start_engine: bool,
    ) -> Self {
        let (bindings, profiles) = match &store {
            Some(store) => (
                store.load_key_bindings().unwrap_or_default(),
                store.load_profiles().unwrap_or_default(),
            ),
            None => (KeyBindingsDoc::default(), AppProfilesDoc::default()),
        };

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

        let mut app = Self {
            store,
            bindings,
            profiles,
            engine: None,
            engine_ready: false,
            devices: Vec::new(),
            active_profile: None,
            current_window: None,
            last_external_window: None,
            last_action: None,
            errors: Vec::new(),
            tab: 0,
            scope: EditingScope::Global,
            selected_button: ButtonId::Ok,
            scroll: ScrollHandle::new(),
            scope_select,
        };

        if start_engine {
            app.start_engine(cx);
            app.start_window_fallback(cx);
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

    fn on_engine_event(&mut self, ev: EngineEvent) {
        match ev {
            EngineEvent::DeviceConnected(id) => {
                if !self.devices.iter().any(|d| d.path == id.path) {
                    self.devices.push(id);
                }
                self.errors.retain(|e| !e.contains("无权访问"));
            }
            EngineEvent::DeviceLost(path) => {
                self.devices.retain(|d| d.path != path);
            }
            EngineEvent::ProfileSwitched { name } => {
                self.active_profile = name;
            }
            EngineEvent::WindowChanged(win) => {
                self.set_current_window(win);
            }
            EngineEvent::ActionExecuted { label } => {
                self.last_action = Some(label);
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
        if let Some(engine) = self.engine.take() {
            engine.shutdown();
        }
    }
}
