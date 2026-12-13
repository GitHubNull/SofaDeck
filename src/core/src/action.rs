use serde::{Deserialize, Deserializer, Serialize};
use serde_yaml::Value;
use sofadec_platform::OutKey;
use thiserror::Error;

pub const MAX_COMPOSITE_STEPS: usize = 20;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    Disabled,
    KeyCombo { keys: Vec<OutKey> },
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
    MouseLeftClick,
    MouseRightClick,
    MouseMiddleClick,
    MouseWheelUp,
    MouseWheelDown,
    MouseMove { dx: i32, dy: i32 },
    LaunchApp { target: String },
    Composite { steps: Vec<Action> },
}

#[derive(Debug, Error)]
pub enum ActionError {
    #[error("组合动作至少需要一个步骤")]
    EmptyComposite,
    #[error("组合动作最多 {MAX_COMPOSITE_STEPS} 个步骤")]
    TooManySteps,
    #[error("组合动作内不允许嵌套组合动作")]
    NestedComposite,
    #[error("组合键至少需要一个按键")]
    EmptyKeyCombo,
    #[error("应用启动目标不能为空")]
    EmptyLaunchTarget,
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
            Action::MouseLeftClick => "mouse_left_click",
            Action::MouseRightClick => "mouse_right_click",
            Action::MouseMiddleClick => "mouse_middle_click",
            Action::MouseWheelUp => "mouse_wheel_up",
            Action::MouseWheelDown => "mouse_wheel_down",
            Action::MouseMove { .. } => "mouse_move",
            Action::LaunchApp { .. } => "launch_app",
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
            Action::MouseLeftClick => "鼠标左键单击".into(),
            Action::MouseRightClick => "鼠标右键单击".into(),
            Action::MouseMiddleClick => "鼠标中键单击".into(),
            Action::MouseWheelUp => "鼠标滚轮向上".into(),
            Action::MouseWheelDown => "鼠标滚轮向下".into(),
            Action::MouseMove { dx, dy } => format!("鼠标移动 ({dx}, {dy})"),
            Action::LaunchApp { target } => format!("启动应用: {target}"),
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
            "mouse_left_click" => Some(Action::MouseLeftClick),
            "mouse_right_click" => Some(Action::MouseRightClick),
            "mouse_middle_click" => Some(Action::MouseMiddleClick),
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
