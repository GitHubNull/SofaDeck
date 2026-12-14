use sofadec_core::{Action, ButtonTrigger, CloseMode, FocusMode};
use sofadec_platform::OutKey;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ParamKind {
    None,
    Combo,
    LaunchTarget,
    CloseTarget,
    FocusShortcut,
    FocusPoint,
    MouseMove,
}

pub(crate) struct Preset {
    pub(crate) label: &'static str,
    pub(crate) action: Action,
    pub(crate) param: ParamKind,
    long_only: bool,
}

impl Preset {
    fn simple(label: &'static str, action: Action) -> Self {
        Self {
            label,
            action,
            param: ParamKind::None,
            long_only: false,
        }
    }

    fn param(label: &'static str, action: Action, param: ParamKind) -> Self {
        Self {
            label,
            action,
            param,
            long_only: false,
        }
    }

    fn hold(label: &'static str, action: Action) -> Self {
        Self {
            long_only: true,
            ..Self::simple(label, action)
        }
    }
}

fn presets() -> &'static [Preset] {
    static PRESETS: std::sync::LazyLock<Vec<Preset>> = std::sync::LazyLock::new(|| {
        use sofadec_platform::OutKey as K;
        let combo = |keys: Vec<K>| Action::KeyCombo { keys };
        vec![
            Preset::simple("无动作 / 清除", Action::Disabled),
            Preset::simple("Esc", Action::Escape),
            Preset::simple("回车 Enter", Action::Return),
            Preset::simple("方向键 ↑", Action::ArrowUp),
            Preset::simple("方向键 ↓", Action::ArrowDown),
            Preset::simple("方向键 ←", Action::ArrowLeft),
            Preset::simple("方向键 →", Action::ArrowRight),
            Preset::simple("退格 Backspace", Action::DeleteBackward),
            Preset::simple("显示桌面 (Super+D)", Action::ShowDesktop),
            Preset::simple("右键菜单 (Menu)", Action::ContextMenu),
            Preset::simple("切换应用 (Alt+Tab)", Action::AppSwitcher),
            Preset::simple("系统音量 +", Action::SystemVolumeUp),
            Preset::simple("系统音量 −", Action::SystemVolumeDown),
            Preset::simple("系统静音", Action::SystemVolumeMute),
            Preset::simple("播放 / 暂停", Action::PlayPause),
            Preset::simple("语音模式切换", Action::VoiceModeCycle),
            Preset::simple("鼠标左键单击", Action::MouseLeftClick),
            Preset::simple("鼠标右键单击", Action::MouseRightClick),
            Preset::simple("鼠标中键单击", Action::MouseMiddleClick),
            Preset::simple("鼠标侧键 X1 单击", Action::MouseX1Click),
            Preset::simple("鼠标侧键 X2 单击", Action::MouseX2Click),
            Preset::simple("鼠标滚轮向上", Action::MouseWheelUp),
            Preset::simple("鼠标滚轮向下", Action::MouseWheelDown),
            Preset::hold("鼠标左键按住（拖拽）", Action::MouseLeftHold),
            Preset::hold("鼠标右键按住", Action::MouseRightHold),
            Preset::hold("鼠标侧键 X1 按住", Action::MouseX1Hold),
            Preset::hold("鼠标侧键 X2 按住", Action::MouseX2Hold),
            Preset::simple(
                "关闭前台窗口 (WM_CLOSE)",
                Action::CloseApplication {
                    mode: CloseMode::Current,
                    target: None,
                },
            ),
            Preset::param(
                "关闭指定应用（按进程名）…",
                Action::CloseApplication {
                    mode: CloseMode::Specified,
                    target: Some(String::new()),
                },
                ParamKind::CloseTarget,
            ),
            Preset::param(
                "聚焦输入框：快捷键…",
                Action::FocusInput {
                    mode: FocusMode::Shortcut,
                    keys: vec![K::F13],
                    x: 0,
                    y: 0,
                },
                ParamKind::FocusShortcut,
            ),
            Preset::param(
                "聚焦输入框：点击坐标…",
                Action::FocusInput {
                    mode: FocusMode::Point,
                    keys: vec![],
                    x: 0,
                    y: 0,
                },
                ParamKind::FocusPoint,
            ),
            Preset::simple("组合键: Ctrl+C 复制", combo(vec![K::LeftCtrl, K::C])),
            Preset::simple("组合键: Ctrl+V 粘贴", combo(vec![K::LeftCtrl, K::V])),
            Preset::simple("组合键: Ctrl+Z 撤销", combo(vec![K::LeftCtrl, K::Z])),
            Preset::simple("组合键: Ctrl+T 新标签页", combo(vec![K::LeftCtrl, K::T])),
            Preset::simple("组合键: Ctrl+W 关闭标签页", combo(vec![K::LeftCtrl, K::W])),
            Preset::simple(
                "组合键: Ctrl+Shift+T 恢复标签页",
                combo(vec![K::LeftCtrl, K::LeftShift, K::T]),
            ),
            Preset::simple("组合键: Alt+F4 关闭窗口", combo(vec![K::LeftAlt, K::F4])),
            Preset::simple("组合键: F5 刷新", combo(vec![K::F5])),
            Preset::simple("组合键: F11 全屏", combo(vec![K::F11])),
            Preset::param("自定义组合键…", combo(vec![K::F13]), ParamKind::Combo),
            Preset::param(
                "启动应用…",
                Action::LaunchApp {
                    target: String::new(),
                },
                ParamKind::LaunchTarget,
            ),
            Preset::param(
                "鼠标移动…",
                Action::MouseMove { dx: 40, dy: 0 },
                ParamKind::MouseMove,
            ),
        ]
    });
    &PRESETS
}

pub(crate) fn visible_presets(trigger: ButtonTrigger) -> Vec<&'static Preset> {
    presets()
        .iter()
        .filter(|p| !p.long_only || trigger == ButtonTrigger::LongPress)
        .collect()
}

pub(crate) fn combo_text(keys: &[OutKey]) -> String {
    keys.iter().map(|k| k.label()).collect::<Vec<_>>().join("+")
}

pub(crate) fn parse_combo(text: &str) -> Option<Action> {
    let mut keys = Vec::new();
    for part in text.split(['+', ' ']).filter(|s| !s.is_empty()) {
        let norm = part.trim().to_lowercase();
        let key = match norm.as_str() {
            "ctrl" | "lctrl" | "left_ctrl" => OutKey::LeftCtrl,
            "rctrl" | "right_ctrl" => OutKey::RightCtrl,
            "alt" | "lalt" | "left_alt" => OutKey::LeftAlt,
            "shift" | "lshift" | "left_shift" => OutKey::LeftShift,
            "super" | "win" | "meta" | "lsuper" | "left_super" => OutKey::LeftSuper,
            "rsuper" | "right_super" => OutKey::RightSuper,
            "up" | "↑" => OutKey::Up,
            "down" | "↓" => OutKey::Down,
            "left" | "←" => OutKey::Left,
            "right" | "→" => OutKey::Right,
            "space" => OutKey::Space,
            "enter" | "return" => OutKey::Return,
            "esc" | "escape" => OutKey::Escape,
            "tab" => OutKey::Tab,
            "backspace" => OutKey::Backspace,
            "delete" => OutKey::Delete,
            "home" => OutKey::Home,
            "end" => OutKey::End,
            "pageup" => OutKey::PageUp,
            "pagedown" => OutKey::PageDown,
            "insert" => OutKey::Insert,
            "menu" => OutKey::Menu,
            "printscreen" => OutKey::PrintScreen,
            "capslock" => OutKey::CapsLock,
            single if single.len() == 1 => {
                let ch = single.chars().next()?;
                OutKey::ALL
                    .iter()
                    .copied()
                    .find(|k| k.label().to_lowercase() == single && ch.is_ascii_alphanumeric())?
            }
            fkey if fkey.starts_with('f') => {
                let n: u8 = fkey[1..].parse().ok()?;
                if !(1..=24).contains(&n) {
                    return None;
                }
                OutKey::ALL
                    .iter()
                    .copied()
                    .find(|k| k.label() == format!("F{n}"))?
            }
            _ => return None,
        };
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    if keys.is_empty() {
        None
    } else {
        Some(Action::KeyCombo { keys })
    }
}
