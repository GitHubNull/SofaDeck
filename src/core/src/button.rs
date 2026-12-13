use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonId {
    Mic,
    Power,
    Up,
    Down,
    Left,
    Right,
    Ok,
    Back,
    VolumeUp,
    VolumeDown,
    VolumeMute,
    Home,
    Menu,
    Tv,
    Youtube,
    Netflix,
    InputSwitch,
    PlayPause,
}

impl ButtonId {
    pub const ALL: &'static [ButtonId] = &[
        ButtonId::Up,
        ButtonId::Down,
        ButtonId::Left,
        ButtonId::Right,
        ButtonId::Ok,
        ButtonId::Back,
        ButtonId::Home,
        ButtonId::Menu,
        ButtonId::Tv,
        ButtonId::VolumeUp,
        ButtonId::VolumeDown,
        ButtonId::VolumeMute,
        ButtonId::Power,
        ButtonId::Mic,
        ButtonId::Youtube,
        ButtonId::Netflix,
        ButtonId::InputSwitch,
        ButtonId::PlayPause,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ButtonId::Mic => "语音",
            ButtonId::Power => "电源",
            ButtonId::Up => "方向 ↑",
            ButtonId::Down => "方向 ↓",
            ButtonId::Left => "方向 ←",
            ButtonId::Right => "方向 →",
            ButtonId::Ok => "确认 OK",
            ButtonId::Back => "返回",
            ButtonId::VolumeUp => "音量 +",
            ButtonId::VolumeDown => "音量 −",
            ButtonId::VolumeMute => "静音",
            ButtonId::Home => "主页",
            ButtonId::Menu => "菜单",
            ButtonId::Tv => "TV / 输入源",
            ButtonId::Youtube => "YouTube",
            ButtonId::Netflix => "Netflix",
            ButtonId::InputSwitch => "输入源",
            ButtonId::PlayPause => "播放 / 暂停",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonTrigger {
    SingleClick,
    DoubleClick,
    LongPress,
}

impl ButtonTrigger {
    pub const ALL: &'static [ButtonTrigger] = &[
        ButtonTrigger::SingleClick,
        ButtonTrigger::DoubleClick,
        ButtonTrigger::LongPress,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ButtonTrigger::SingleClick => "单击",
            ButtonTrigger::DoubleClick => "双击",
            ButtonTrigger::LongPress => "长按",
        }
    }
}
