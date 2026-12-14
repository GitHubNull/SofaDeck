use serde::{Deserialize, Deserializer, Serialize};
use serde_yaml::Value;
use sofadec_platform::OutKey;
use thiserror::Error;

pub const MAX_COMPOSITE_STEPS: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseMode {
    Current,
    Specified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusMode {
    Shortcut,
    Point,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    Disabled,
    KeyCombo {
        keys: Vec<OutKey>,
    },
    Escape,
    Return,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    DeleteBackward,
    ShowDesktop,
    ContextMenu,
    AppSwitcher,
    SystemVolumeUp,
    SystemVolumeDown,
    SystemVolumeMute,
    PlayPause,
    VoiceModeCycle,
    MouseLeftClick,
    MouseRightClick,
    MouseMiddleClick,
    MouseX1Click,
    MouseX2Click,
    MouseLeftHold,
    MouseRightHold,
    MouseX1Hold,
    MouseX2Hold,
    MouseWheelUp,
    MouseWheelDown,
    MouseMove {
        dx: i32,
        dy: i32,
    },
    LaunchApp {
        target: String,
    },
    CloseApplication {
        mode: CloseMode,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
    },
    FocusInput {
        mode: FocusMode,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        keys: Vec<OutKey>,
        #[serde(default, skip_serializing_if = "is_zero")]
        x: i32,
        #[serde(default, skip_serializing_if = "is_zero")]
        y: i32,
    },
    Composite {
        steps: Vec<Action>,
    },
}

fn is_zero(v: &i32) -> bool {
    *v == 0
}

#[derive(Debug, Error)]
pub enum ActionError {
    #[error("组合动作至少需要一个步骤")]
    EmptyComposite,
    #[error("组合动作最多 {MAX_COMPOSITE_STEPS} 个步骤")]
    TooManySteps,
    #[error("组合动作内不允许嵌套组合动作")]
    NestedComposite,
    #[error("组合动作内不允许鼠标按住类动作")]
    HoldNotAllowedInComposite,
    #[error("组合动作内不允许聚焦输入框动作")]
    FocusNotAllowedInComposite,
    #[error("组合动作内不允许语音模式切换动作")]
    VoiceModeCycleNotAllowedInComposite,
    #[error("组合键至少需要一个按键")]
    EmptyKeyCombo,
    #[error("应用启动目标不能为空")]
    EmptyLaunchTarget,
    #[error("关闭指定应用必须提供进程名")]
    EmptyCloseTarget,
    #[error("点击坐标必须在 0..=32767 范围内")]
    InvalidFocusPoint,
    #[error("未知或 v2 保留动作类型")]
    Unsupported,
}

impl Action {
    pub fn is_configured(&self) -> bool {
        !matches!(self, Action::Disabled)
    }

    /// Key-like actions stay pressed for the whole physical hold when no
    /// secondary gesture is configured (X server / OS provides autorepeat).
    pub fn is_key_hold(&self) -> bool {
        matches!(
            self,
            Action::KeyCombo { .. }
                | Action::Escape
                | Action::Return
                | Action::ArrowUp
                | Action::ArrowDown
                | Action::ArrowLeft
                | Action::ArrowRight
                | Action::DeleteBackward
                | Action::ShowDesktop
                | Action::ContextMenu
                | Action::AppSwitcher
                | Action::SystemVolumeUp
                | Action::SystemVolumeDown
                | Action::SystemVolumeMute
                | Action::PlayPause
        )
    }

    /// Mouse-hold actions follow the physical key: press on long-press trigger,
    /// release when the remote button is released.
    pub fn is_hold_only(&self) -> bool {
        matches!(
            self,
            Action::MouseLeftHold
                | Action::MouseRightHold
                | Action::MouseX1Hold
                | Action::MouseX2Hold
        )
    }

    pub fn kind_str(&self) -> &'static str {
        match self {
            Action::Disabled => "disabled",
            Action::KeyCombo { .. } => "key_combo",
            Action::Escape => "escape",
            Action::Return => "return",
            Action::ArrowUp => "arrow_up",
            Action::ArrowDown => "arrow_down",
            Action::ArrowLeft => "arrow_left",
            Action::ArrowRight => "arrow_right",
            Action::DeleteBackward => "delete_backward",
            Action::ShowDesktop => "show_desktop",
            Action::ContextMenu => "context_menu",
            Action::AppSwitcher => "app_switcher",
            Action::SystemVolumeUp => "system_volume_up",
            Action::SystemVolumeDown => "system_volume_down",
            Action::SystemVolumeMute => "system_volume_mute",
            Action::PlayPause => "play_pause",
            Action::VoiceModeCycle => "voice_mode_cycle",
            Action::MouseLeftClick => "mouse_left_click",
            Action::MouseRightClick => "mouse_right_click",
            Action::MouseMiddleClick => "mouse_middle_click",
            Action::MouseX1Click => "mouse_x1_click",
            Action::MouseX2Click => "mouse_x2_click",
            Action::MouseLeftHold => "mouse_left_hold",
            Action::MouseRightHold => "mouse_right_hold",
            Action::MouseX1Hold => "mouse_x1_hold",
            Action::MouseX2Hold => "mouse_x2_hold",
            Action::MouseWheelUp => "mouse_wheel_up",
            Action::MouseWheelDown => "mouse_wheel_down",
            Action::MouseMove { .. } => "mouse_move",
            Action::LaunchApp { .. } => "launch_app",
            Action::CloseApplication { .. } => "close_application",
            Action::FocusInput { .. } => "focus_input",
            Action::Composite { .. } => "composite",
        }
    }

    pub fn label(&self) -> String {
        match self {
            Action::Disabled => "无动作".into(),
            Action::KeyCombo { keys } => {
                if keys.is_empty() {
                    "组合键（空）".into()
                } else {
                    let mut sorted = keys.clone();
                    sorted.sort_by_key(|k| {
                        (k.modifier_rank().is_none(), k.modifier_rank().unwrap_or(0))
                    });
                    sorted
                        .iter()
                        .map(|k| k.label())
                        .collect::<Vec<_>>()
                        .join(" + ")
                }
            }
            Action::Escape => "Esc".into(),
            Action::Return => "回车 Enter".into(),
            Action::ArrowUp => "方向键 ↑".into(),
            Action::ArrowDown => "方向键 ↓".into(),
            Action::ArrowLeft => "方向键 ←".into(),
            Action::ArrowRight => "方向键 →".into(),
            Action::DeleteBackward => "退格 Backspace".into(),
            Action::ShowDesktop => "显示桌面 (Super+D)".into(),
            Action::ContextMenu => "右键菜单".into(),
            Action::AppSwitcher => "切换应用 (Alt+Tab)".into(),
            Action::SystemVolumeUp => "系统音量 +".into(),
            Action::SystemVolumeDown => "系统音量 −".into(),
            Action::SystemVolumeMute => "系统静音".into(),
            Action::PlayPause => "播放 / 暂停".into(),
            Action::VoiceModeCycle => "语音模式切换".into(),
            Action::MouseLeftClick => "鼠标左键单击".into(),
            Action::MouseRightClick => "鼠标右键单击".into(),
            Action::MouseMiddleClick => "鼠标中键单击".into(),
            Action::MouseX1Click => "鼠标侧键 X1 单击".into(),
            Action::MouseX2Click => "鼠标侧键 X2 单击".into(),
            Action::MouseLeftHold => "鼠标左键按住（拖拽）".into(),
            Action::MouseRightHold => "鼠标右键按住".into(),
            Action::MouseX1Hold => "鼠标侧键 X1 按住".into(),
            Action::MouseX2Hold => "鼠标侧键 X2 按住".into(),
            Action::MouseWheelUp => "鼠标滚轮向上".into(),
            Action::MouseWheelDown => "鼠标滚轮向下".into(),
            Action::MouseMove { dx, dy } => format!("鼠标移动 ({dx}, {dy})"),
            Action::LaunchApp { target } => format!("启动应用: {target}"),
            Action::CloseApplication { mode, target } => match mode {
                CloseMode::Current => "关闭前台窗口".into(),
                CloseMode::Specified => {
                    format!("关闭应用: {}", target.as_deref().unwrap_or("（未指定）"))
                }
            },
            Action::FocusInput { mode, keys, x, y } => match mode {
                FocusMode::Shortcut if !keys.is_empty() => {
                    let combo = Action::KeyCombo { keys: keys.clone() };
                    format!("聚焦输入框（快捷键 {}）", combo.label())
                }
                FocusMode::Shortcut => "聚焦输入框（快捷键）".into(),
                FocusMode::Point => format!("聚焦输入框（点击 {x}, {y}）"),
            },
            Action::Composite { steps } => format!("组合动作（{} 步）", steps.len()),
        }
    }

    pub fn validate(&self) -> Result<(), ActionError> {
        match self {
            Action::Disabled => Err(ActionError::Unsupported),
            Action::KeyCombo { keys } if keys.is_empty() => Err(ActionError::EmptyKeyCombo),
            Action::KeyCombo { .. } => Ok(()),
            Action::LaunchApp { target } if target.trim().is_empty() => {
                Err(ActionError::EmptyLaunchTarget)
            }
            Action::LaunchApp { .. } => Ok(()),
            Action::CloseApplication {
                mode: CloseMode::Specified,
                target,
            } if target.as_deref().map(str::trim).unwrap_or("").is_empty() => {
                Err(ActionError::EmptyCloseTarget)
            }
            Action::CloseApplication { .. } => Ok(()),
            Action::FocusInput {
                mode: FocusMode::Shortcut,
                keys,
                ..
            } if keys.is_empty() => Err(ActionError::EmptyKeyCombo),
            Action::FocusInput {
                mode: FocusMode::Point,
                x,
                y,
                ..
            } if !(0..=i16::MAX as i32).contains(x) || !(0..=i16::MAX as i32).contains(y) => {
                Err(ActionError::InvalidFocusPoint)
            }
            Action::FocusInput { .. } => Ok(()),
            Action::Composite { steps } => {
                if steps.is_empty() {
                    return Err(ActionError::EmptyComposite);
                }
                if steps.len() > MAX_COMPOSITE_STEPS {
                    return Err(ActionError::TooManySteps);
                }
                for step in steps {
                    if matches!(step, Action::Composite { .. }) {
                        return Err(ActionError::NestedComposite);
                    }
                    if step.is_hold_only() {
                        return Err(ActionError::HoldNotAllowedInComposite);
                    }
                    if matches!(step, Action::FocusInput { .. }) {
                        return Err(ActionError::FocusNotAllowedInComposite);
                    }
                    if matches!(step, Action::VoiceModeCycle) {
                        return Err(ActionError::VoiceModeCycleNotAllowedInComposite);
                    }
                    step.validate()?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Fail-closed parse: unknown v2 action kinds or malformed payloads degrade
    /// to `Disabled` so a single bad binding never wipes out the whole config.
    fn from_value(value: Value) -> Self {
        let Some(obj) = value.as_mapping() else {
            return Action::Disabled;
        };
        let kind = obj.get("kind").and_then(Value::as_str).unwrap_or("");
        let unit = match kind {
            "disabled" => Some(Action::Disabled),
            "escape" => Some(Action::Escape),
            "return" => Some(Action::Return),
            "arrow_up" => Some(Action::ArrowUp),
            "arrow_down" => Some(Action::ArrowDown),
            "arrow_left" => Some(Action::ArrowLeft),
            "arrow_right" => Some(Action::ArrowRight),
            "delete_backward" => Some(Action::DeleteBackward),
            "show_desktop" => Some(Action::ShowDesktop),
            "context_menu" => Some(Action::ContextMenu),
            "app_switcher" => Some(Action::AppSwitcher),
            "system_volume_up" => Some(Action::SystemVolumeUp),
            "system_volume_down" => Some(Action::SystemVolumeDown),
            "system_volume_mute" => Some(Action::SystemVolumeMute),
            "play_pause" => Some(Action::PlayPause),
            "voice_mode_cycle" => Some(Action::VoiceModeCycle),
            "mouse_left_click" => Some(Action::MouseLeftClick),
            "mouse_right_click" => Some(Action::MouseRightClick),
            "mouse_middle_click" => Some(Action::MouseMiddleClick),
            "mouse_x1_click" => Some(Action::MouseX1Click),
            "mouse_x2_click" => Some(Action::MouseX2Click),
            "mouse_left_hold" => Some(Action::MouseLeftHold),
            "mouse_right_hold" => Some(Action::MouseRightHold),
            "mouse_x1_hold" => Some(Action::MouseX1Hold),
            "mouse_x2_hold" => Some(Action::MouseX2Hold),
            "mouse_wheel_up" => Some(Action::MouseWheelUp),
            "mouse_wheel_down" => Some(Action::MouseWheelDown),
            _ => None,
        };
        if let Some(action) = unit {
            return action;
        }

        let parsed = match kind {
            "key_combo" => {
                serde_yaml::from_value(obj.get("keys").cloned().unwrap_or(Value::Sequence(vec![])))
                    .map(|keys| Action::KeyCombo { keys })
                    .unwrap_or(Action::Disabled)
            }
            "mouse_move" => {
                let dx = obj.get("dx").and_then(Value::as_i64).unwrap_or(0) as i32;
                let dy = obj.get("dy").and_then(Value::as_i64).unwrap_or(0) as i32;
                Action::MouseMove { dx, dy }
            }
            "launch_app" => {
                let target = obj
                    .get("target")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                Action::LaunchApp { target }
            }
            "close_application" => {
                let Some(mode) = obj
                    .get("mode")
                    .and_then(Value::as_str)
                    .and_then(|s| serde_yaml::from_value(Value::String(s.into())).ok())
                else {
                    return Action::Disabled;
                };
                let target = obj
                    .get("target")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                Action::CloseApplication { mode, target }
            }
            "focus_input" => {
                let Some(mode) = obj
                    .get("mode")
                    .and_then(Value::as_str)
                    .and_then(|s| serde_yaml::from_value(Value::String(s.into())).ok())
                else {
                    return Action::Disabled;
                };
                let keys = match obj.get("keys") {
                    Some(v) => serde_yaml::from_value(v.clone()).unwrap_or_default(),
                    None => Vec::new(),
                };
                let default_coord = match mode {
                    FocusMode::Shortcut => 0,
                    FocusMode::Point => -1,
                };
                let x = obj
                    .get("x")
                    .and_then(Value::as_i64)
                    .unwrap_or(default_coord);
                let y = obj
                    .get("y")
                    .and_then(Value::as_i64)
                    .unwrap_or(default_coord);
                let (Ok(x), Ok(y)) = (i32::try_from(x), i32::try_from(y)) else {
                    return Action::Disabled;
                };
                Action::FocusInput { mode, keys, x, y }
            }
            "composite" => serde_yaml::from_value::<Vec<Value>>(
                obj.get("steps").cloned().unwrap_or(Value::Sequence(vec![])),
            )
            .map(|raw| Action::Composite {
                steps: raw.into_iter().map(Action::from_value).collect(),
            })
            .unwrap_or(Action::Disabled),
            _ => return Action::Disabled,
        };
        if parsed.validate().is_ok() {
            parsed
        } else {
            Action::Disabled
        }
    }
}

impl<'de> Deserialize<'de> for Action {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        Ok(Action::from_value(value))
    }
}
