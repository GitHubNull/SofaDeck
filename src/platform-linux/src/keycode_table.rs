use std::collections::BTreeMap;

use sofadec_core::ButtonId;
use sofadec_platform::OutKey;

/// Built-in evdev key code -> logical remote button table.
/// Codes verified against Google Chromecast Voice Remote (18d1:9450) on BlueZ HID-over-GATT.
pub struct KeycodeTable {
    map: BTreeMap<u16, ButtonId>,
}

impl Default for KeycodeTable {
    fn default() -> Self {
        Self::builtin()
    }
}

impl KeycodeTable {
    pub fn builtin() -> Self {
        use evdev::KeyCode;
        let pairs = [
            (KeyCode::KEY_UP.0, ButtonId::Up),
            (KeyCode::KEY_DOWN.0, ButtonId::Down),
            (KeyCode::KEY_LEFT.0, ButtonId::Left),
            (KeyCode::KEY_RIGHT.0, ButtonId::Right),
            (KeyCode::KEY_ENTER.0, ButtonId::Ok),
            // Google Chromecast Voice Remote reports the D-pad center OK as KEY_SELECT (353).
            (KeyCode::KEY_SELECT.0, ButtonId::Ok),
            (KeyCode::KEY_BACK.0, ButtonId::Back),
            (KeyCode::KEY_ESC.0, ButtonId::Back),
            (KeyCode::KEY_HOMEPAGE.0, ButtonId::Home),
            (KeyCode::KEY_MENU.0, ButtonId::Menu),
            (KeyCode::KEY_COMPOSE.0, ButtonId::Menu),
            (KeyCode::KEY_VOLUMEUP.0, ButtonId::VolumeUp),
            (KeyCode::KEY_VOLUMEDOWN.0, ButtonId::VolumeDown),
            (KeyCode::KEY_MUTE.0, ButtonId::VolumeMute),
            (KeyCode::KEY_POWER.0, ButtonId::Power),
            // Power button on 18d1:9450 reports KEY_COFFEE (152, "AL Terminal Lock/Screensaver").
            (KeyCode::KEY_COFFEE.0, ButtonId::Power),
            (KeyCode::KEY_PLAYPAUSE.0, ButtonId::PlayPause),
            (KeyCode::KEY_TV.0, ButtonId::Tv),
            (KeyCode::KEY_VOICECOMMAND.0, ButtonId::Mic),
            // Google Assistant / voice button on Chromecast Voice Remote.
            (KeyCode::KEY_SEARCH.0, ButtonId::Mic),
            // Verified on 18d1:9450 over BlueZ HID-over-GATT (Linux input-event-codes 0x24c/0x24d).
            (0x24c, ButtonId::Youtube),
            (0x24d, ButtonId::Netflix),
            // On 18d1:9450 the physical input-source (▣) key reports KEY_TV (377) above;
            // KEY_PLAYPAUSE (164) is declared in the bitmap but emitted by no physical key.
        ];
        Self {
            map: pairs.into_iter().collect(),
        }
    }

    pub fn with_overrides(overrides: &BTreeMap<u16, ButtonId>) -> Self {
        let mut table = Self::builtin();
        for (code, button) in overrides {
            table.map.insert(*code, *button);
        }
        table
    }

    pub fn lookup(&self, code: u16) -> Option<ButtonId> {
        self.map.get(&code).copied()
    }
}

/// X11 keycodes are evdev code + 8 and capped at 255, so injected codes must be <= 247.
pub const MAX_X11_SAFE_EVDEV_CODE: u16 = 247;

pub fn out_key_code(key: OutKey) -> u16 {
    use evdev::KeyCode;
    let k = match key {
        OutKey::Escape => KeyCode::KEY_ESC,
        OutKey::Return => KeyCode::KEY_ENTER,
        OutKey::Backspace => KeyCode::KEY_BACKSPACE,
        OutKey::Tab => KeyCode::KEY_TAB,
        OutKey::Space => KeyCode::KEY_SPACE,
        OutKey::Up => KeyCode::KEY_UP,
        OutKey::Down => KeyCode::KEY_DOWN,
        OutKey::Left => KeyCode::KEY_LEFT,
        OutKey::Right => KeyCode::KEY_RIGHT,
        OutKey::LeftCtrl => KeyCode::KEY_LEFTCTRL,
        OutKey::LeftShift => KeyCode::KEY_LEFTSHIFT,
        OutKey::LeftAlt => KeyCode::KEY_LEFTALT,
        OutKey::LeftSuper => KeyCode::KEY_LEFTMETA,
        OutKey::RightCtrl => KeyCode::KEY_RIGHTCTRL,
        OutKey::RightShift => KeyCode::KEY_RIGHTSHIFT,
        OutKey::RightAlt => KeyCode::KEY_RIGHTALT,
        OutKey::RightSuper => KeyCode::KEY_RIGHTMETA,
        OutKey::A => KeyCode::KEY_A,
        OutKey::B => KeyCode::KEY_B,
        OutKey::C => KeyCode::KEY_C,
        OutKey::D => KeyCode::KEY_D,
        OutKey::E => KeyCode::KEY_E,
        OutKey::F => KeyCode::KEY_F,
        OutKey::G => KeyCode::KEY_G,
        OutKey::H => KeyCode::KEY_H,
        OutKey::I => KeyCode::KEY_I,
        OutKey::J => KeyCode::KEY_J,
        OutKey::K => KeyCode::KEY_K,
        OutKey::L => KeyCode::KEY_L,
        OutKey::M => KeyCode::KEY_M,
        OutKey::N => KeyCode::KEY_N,
        OutKey::O => KeyCode::KEY_O,
        OutKey::P => KeyCode::KEY_P,
        OutKey::Q => KeyCode::KEY_Q,
        OutKey::R => KeyCode::KEY_R,
        OutKey::S => KeyCode::KEY_S,
        OutKey::T => KeyCode::KEY_T,
        OutKey::U => KeyCode::KEY_U,
        OutKey::V => KeyCode::KEY_V,
        OutKey::W => KeyCode::KEY_W,
        OutKey::X => KeyCode::KEY_X,
        OutKey::Y => KeyCode::KEY_Y,
        OutKey::Z => KeyCode::KEY_Z,
        OutKey::Num0 => KeyCode::KEY_0,
        OutKey::Num1 => KeyCode::KEY_1,
        OutKey::Num2 => KeyCode::KEY_2,
        OutKey::Num3 => KeyCode::KEY_3,
        OutKey::Num4 => KeyCode::KEY_4,
        OutKey::Num5 => KeyCode::KEY_5,
        OutKey::Num6 => KeyCode::KEY_6,
        OutKey::Num7 => KeyCode::KEY_7,
        OutKey::Num8 => KeyCode::KEY_8,
        OutKey::Num9 => KeyCode::KEY_9,
        OutKey::F1 => KeyCode::KEY_F1,
        OutKey::F2 => KeyCode::KEY_F2,
        OutKey::F3 => KeyCode::KEY_F3,
        OutKey::F4 => KeyCode::KEY_F4,
        OutKey::F5 => KeyCode::KEY_F5,
        OutKey::F6 => KeyCode::KEY_F6,
        OutKey::F7 => KeyCode::KEY_F7,
        OutKey::F8 => KeyCode::KEY_F8,
        OutKey::F9 => KeyCode::KEY_F9,
        OutKey::F10 => KeyCode::KEY_F10,
        OutKey::F11 => KeyCode::KEY_F11,
        OutKey::F12 => KeyCode::KEY_F12,
        OutKey::F13 => KeyCode::KEY_F13,
        OutKey::F14 => KeyCode::KEY_F14,
        OutKey::F15 => KeyCode::KEY_F15,
        OutKey::F16 => KeyCode::KEY_F16,
        OutKey::F17 => KeyCode::KEY_F17,
        OutKey::F18 => KeyCode::KEY_F18,
        OutKey::F19 => KeyCode::KEY_F19,
        OutKey::F20 => KeyCode::KEY_F20,
        OutKey::F21 => KeyCode::KEY_F21,
        OutKey::F22 => KeyCode::KEY_F22,
        OutKey::F23 => KeyCode::KEY_F23,
        OutKey::F24 => KeyCode::KEY_F24,
        OutKey::Minus => KeyCode::KEY_MINUS,
        OutKey::Equal => KeyCode::KEY_EQUAL,
        OutKey::LeftBracket => KeyCode::KEY_LEFTBRACE,
        OutKey::RightBracket => KeyCode::KEY_RIGHTBRACE,
        OutKey::Backslash => KeyCode::KEY_BACKSLASH,
        OutKey::Semicolon => KeyCode::KEY_SEMICOLON,
        OutKey::Apostrophe => KeyCode::KEY_APOSTROPHE,
        OutKey::Grave => KeyCode::KEY_GRAVE,
        OutKey::Comma => KeyCode::KEY_COMMA,
        OutKey::Dot => KeyCode::KEY_DOT,
        OutKey::Slash => KeyCode::KEY_SLASH,
        OutKey::Insert => KeyCode::KEY_INSERT,
        OutKey::Delete => KeyCode::KEY_DELETE,
        OutKey::Home => KeyCode::KEY_HOME,
        OutKey::End => KeyCode::KEY_END,
        OutKey::PageUp => KeyCode::KEY_PAGEUP,
        OutKey::PageDown => KeyCode::KEY_PAGEDOWN,
        OutKey::Menu => KeyCode::KEY_MENU,
        OutKey::PrintScreen => KeyCode::KEY_SYSRQ,
        OutKey::ScrollLock => KeyCode::KEY_SCROLLLOCK,
        OutKey::Pause => KeyCode::KEY_PAUSE,
        OutKey::CapsLock => KeyCode::KEY_CAPSLOCK,
        OutKey::NumLock => KeyCode::KEY_NUMLOCK,
        OutKey::VolumeUp => KeyCode::KEY_VOLUMEUP,
        OutKey::VolumeDown => KeyCode::KEY_VOLUMEDOWN,
        OutKey::VolumeMute => KeyCode::KEY_MUTE,
        OutKey::PlayPause => KeyCode::KEY_PLAYPAUSE,
        OutKey::NextTrack => KeyCode::KEY_NEXTSONG,
        OutKey::PrevTrack => KeyCode::KEY_PREVIOUSSONG,
    };
    k.0
}
