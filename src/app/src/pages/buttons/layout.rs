use gpui_kit::{Point, point, px};
use sofadec_core::{Action, ButtonId};

pub const BOARD_H: f32 = 448.0;
pub const CARD_H: f32 = 50.0;
pub const PHOTO_COL_W: f32 = 164.0;
pub const PHOTO_H: f32 = 400.0;
pub const LEFT_PITCH: f32 = 56.0;
pub const RIGHT_PITCH: f32 = 58.0;

pub const LEFT_BUTTONS: &[ButtonId] = &[
    ButtonId::Up,
    ButtonId::Left,
    ButtonId::Ok,
    ButtonId::Down,
    ButtonId::Back,
    ButtonId::Home,
    ButtonId::Youtube,
    ButtonId::Power,
];

pub const RIGHT_BUTTONS: &[ButtonId] = &[
    ButtonId::Mic,
    ButtonId::Right,
    ButtonId::VolumeUp,
    ButtonId::VolumeDown,
    ButtonId::VolumeMute,
    ButtonId::Netflix,
    ButtonId::Tv,
];

pub const EXTRA_BUTTONS: &[ButtonId] =
    &[ButtonId::Menu, ButtonId::InputSwitch, ButtonId::PlayPause];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// Normalized hotspot `(center_x, center_y, width, height)` in `0..1` of the
/// trimmed `doc/assets/remote-chromecast.png` (364x1100).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hotspot {
    pub cx: f32,
    pub cy: f32,
    pub w: f32,
    pub h: f32,
}

pub fn hotspot_for(button: ButtonId) -> Hotspot {
    let (cx, cy, w, h) = match button {
        ButtonId::Up => (0.50, 0.075, 0.22, 0.050),
        ButtonId::Left => (0.22, 0.175, 0.16, 0.060),
        ButtonId::Ok => (0.50, 0.178, 0.28, 0.110),
        ButtonId::Right => (0.78, 0.175, 0.16, 0.060),
        ButtonId::Down => (0.50, 0.272, 0.22, 0.050),
        ButtonId::Back => (0.305, 0.365, 0.26, 0.100),
        ButtonId::Mic => (0.695, 0.365, 0.26, 0.100),
        ButtonId::Home => (0.305, 0.488, 0.26, 0.100),
        ButtonId::VolumeMute => (0.695, 0.488, 0.26, 0.100),
        ButtonId::Youtube => (0.305, 0.610, 0.26, 0.100),
        ButtonId::Netflix => (0.695, 0.610, 0.26, 0.100),
        ButtonId::Power => (0.305, 0.735, 0.20, 0.065),
        ButtonId::Tv => (0.695, 0.735, 0.20, 0.065),
        // Thin side rocker on the right edge of the body (notch at y = 0.362).
        ButtonId::VolumeUp => (0.955, 0.332, 0.075, 0.045),
        ButtonId::VolumeDown => (0.955, 0.392, 0.075, 0.045),
        ButtonId::Menu | ButtonId::InputSwitch | ButtonId::PlayPause => {
            unreachable!("non-physical slot has no remote hotspot")
        }
    };
    Hotspot { cx, cy, w, h }
}

pub fn side_and_index(button: ButtonId) -> Option<(Side, usize)> {
    if let Some(ix) = LEFT_BUTTONS.iter().position(|b| *b == button) {
        return Some((Side::Left, ix));
    }
    RIGHT_BUTTONS
        .iter()
        .position(|b| *b == button)
        .map(|ix| (Side::Right, ix))
}

pub fn card_top(side: Side, index: usize) -> f32 {
    match side {
        Side::Left => 1.0 + index as f32 * LEFT_PITCH,
        Side::Right => {
            let used = (RIGHT_BUTTONS.len() - 1) as f32 * RIGHT_PITCH + CARD_H;
            ((BOARD_H - used) / 2.0) + index as f32 * RIGHT_PITCH
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BoardGeometry {
    pub board_w: f32,
    pub card_w: f32,
    pub photo_x: f32,
    pub photo_y: f32,
    pub photo_w: f32,
    pub photo_h: f32,
}

impl BoardGeometry {
    pub fn compute(board_w: f32, img_w: f32, img_h: f32) -> Self {
        let side_col_w = ((board_w - PHOTO_COL_W) / 2.0).max(0.0);
        let photo_h = PHOTO_H.min(BOARD_H);
        let photo_w = photo_h * (img_w / img_h);
        Self {
            board_w,
            card_w: side_col_w,
            photo_x: (board_w - photo_w) / 2.0,
            photo_y: (BOARD_H - photo_h) / 2.0,
            photo_w,
            photo_h,
        }
    }

    pub fn card_inner_midpoint(&self, button: ButtonId) -> Point<f32> {
        let (side, index) = side_and_index(button).expect("physical button on board");
        let x = match side {
            Side::Left => self.card_w,
            Side::Right => self.board_w - self.card_w,
        };
        point(x, card_top(side, index) + CARD_H / 2.0)
    }

    pub fn hotspot_center(&self, button: ButtonId) -> Point<f32> {
        let hs = hotspot_for(button);
        point(
            self.photo_x + hs.cx * self.photo_w,
            self.photo_y + hs.cy * self.photo_h,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BezierRoute {
    pub start: Point<f32>,
    pub ctrl1: Point<f32>,
    pub ctrl2: Point<f32>,
    pub end: Point<f32>,
}

pub fn connector_route(start: Point<f32>, end: Point<f32>, side: Side) -> BezierRoute {
    let dir = match side {
        Side::Left => 1.0,
        Side::Right => -1.0,
    };
    let r = 40.0_f32.min((end.x - start.x).abs() / 2.0);
    BezierRoute {
        start,
        ctrl1: point(start.x + dir * r, start.y),
        ctrl2: point(end.x - dir * r, end.y),
        end,
    }
}

pub fn to_gpui(p: Point<f32>, origin: Point<gpui_kit::Pixels>) -> Point<gpui_kit::Pixels> {
    point(origin.x + px(p.x), origin.y + px(p.y))
}

pub fn short_key_label(button: ButtonId) -> &'static str {
    match button {
        ButtonId::Up => "上键",
        ButtonId::Down => "下键",
        ButtonId::Left => "左键",
        ButtonId::Right => "右键",
        ButtonId::Ok => "确定键",
        ButtonId::Back => "返回键",
        ButtonId::Home => "主页键",
        ButtonId::Mic => "语音键",
        ButtonId::VolumeUp => "音量 +",
        ButtonId::VolumeDown => "音量 −",
        ButtonId::VolumeMute => "静音键",
        ButtonId::Power => "电源键",
        ButtonId::Tv => "信源键",
        ButtonId::Youtube => "YouTube 键",
        ButtonId::Netflix => "Netflix 键",
        ButtonId::Menu => "菜单键",
        ButtonId::InputSwitch => "输入源键",
        ButtonId::PlayPause => "播放 / 暂停键",
    }
}

pub fn compact_action_label(action: &Action) -> String {
    match action {
        Action::Disabled => "已屏蔽".into(),
        Action::ArrowUp => "↑".into(),
        Action::ArrowDown => "↓".into(),
        Action::ArrowLeft => "←".into(),
        Action::ArrowRight => "→".into(),
        Action::Return => "回车".into(),
        Action::Escape => "Esc".into(),
        Action::DeleteBackward => "退格".into(),
        Action::SystemVolumeUp => "Vol +".into(),
        Action::SystemVolumeDown => "Vol −".into(),
        Action::SystemVolumeMute => "静音".into(),
        Action::ShowDesktop => "显示桌面".into(),
        Action::ContextMenu => "右键菜单".into(),
        Action::AppSwitcher => "切换应用".into(),
        Action::PlayPause => "播放 / 暂停".into(),
        Action::MouseLeftClick => "左键单击".into(),
        Action::MouseRightClick => "右键单击".into(),
        Action::MouseMiddleClick => "中键单击".into(),
        Action::MouseWheelUp => "向上滚动".into(),
        Action::MouseWheelDown => "向下滚动".into(),
        Action::LaunchApp { target } => format!("启动 {target}"),
        Action::CloseApplication { mode, .. } => match mode {
            sofadec_core::CloseMode::Current => "关闭窗口".into(),
            sofadec_core::CloseMode::Specified => action.label(),
        },
        Action::KeyCombo { keys } => {
            let full = action.label();
            if keys.is_empty() {
                full
            } else {
                full.replace(" + ", "+")
            }
        }
        _ => action.label(),
    }
}
