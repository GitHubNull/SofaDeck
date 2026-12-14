use std::fmt;
use std::path::PathBuf;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyState {
    Pressed,
    Released,
    Repeat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawKeyEvent {
    pub code: u16,
    pub state: KeyState,
    pub at: Instant,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceIdentity {
    pub name: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub version: u16,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowIdentity {
    pub wm_class: String,
    pub wm_instance: String,
    pub process: String,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Side,
    Extra,
}

macro_rules! define_out_keys {
    ($($variant:ident => ($ser:literal, $label:literal)),* $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum OutKey {
            $(
                #[serde(rename = $ser)]
                $variant,
            )*
        }

        impl OutKey {
            pub const ALL: &'static [OutKey] = &[$(OutKey::$variant),*];

            pub fn label(self) -> &'static str {
                match self {
                    $(OutKey::$variant => $label,)*
                }
            }

            pub fn modifier_rank(self) -> Option<u8> {
                match self {
                    OutKey::LeftCtrl | OutKey::RightCtrl => Some(0),
                    OutKey::LeftAlt | OutKey::RightAlt => Some(1),
                    OutKey::LeftShift | OutKey::RightShift => Some(2),
                    OutKey::LeftSuper | OutKey::RightSuper => Some(3),
                    _ => None,
                }
            }
        }
    };
}

define_out_keys!(
    Escape => ("escape", "Esc"),
    Return => ("return", "Enter"),
    Backspace => ("backspace", "Backspace"),
    Tab => ("tab", "Tab"),
    Space => ("space", "Space"),
    Up => ("up", "↑"),
    Down => ("down", "↓"),
    Left => ("left", "←"),
    Right => ("right", "→"),
    LeftCtrl => ("left_ctrl", "LCtrl"),
    LeftShift => ("left_shift", "LShift"),
    LeftAlt => ("left_alt", "LAlt"),
    LeftSuper => ("left_super", "Super"),
    RightCtrl => ("right_ctrl", "RCtrl"),
    RightShift => ("right_shift", "RShift"),
    RightAlt => ("right_alt", "RAlt"),
    RightSuper => ("right_super", "RSuper"),
    A => ("a", "A"),
    B => ("b", "B"),
    C => ("c", "C"),
    D => ("d", "D"),
    E => ("e", "E"),
    F => ("f", "F"),
    G => ("g", "G"),
    H => ("h", "H"),
    I => ("i", "I"),
    J => ("j", "J"),
    K => ("k", "K"),
    L => ("l", "L"),
    M => ("m", "M"),
    N => ("n", "N"),
    O => ("o", "O"),
    P => ("p", "P"),
    Q => ("q", "Q"),
    R => ("r", "R"),
    S => ("s", "S"),
    T => ("t", "T"),
    U => ("u", "U"),
    V => ("v", "V"),
    W => ("w", "W"),
    X => ("x", "X"),
    Y => ("y", "Y"),
    Z => ("z", "Z"),
    Num0 => ("num0", "0"),
    Num1 => ("num1", "1"),
    Num2 => ("num2", "2"),
    Num3 => ("num3", "3"),
    Num4 => ("num4", "4"),
    Num5 => ("num5", "5"),
    Num6 => ("num6", "6"),
    Num7 => ("num7", "7"),
    Num8 => ("num8", "8"),
    Num9 => ("num9", "9"),
    F1 => ("f1", "F1"),
    F2 => ("f2", "F2"),
    F3 => ("f3", "F3"),
    F4 => ("f4", "F4"),
    F5 => ("f5", "F5"),
    F6 => ("f6", "F6"),
    F7 => ("f7", "F7"),
    F8 => ("f8", "F8"),
    F9 => ("f9", "F9"),
    F10 => ("f10", "F10"),
    F11 => ("f11", "F11"),
    F12 => ("f12", "F12"),
    F13 => ("f13", "F13"),
    F14 => ("f14", "F14"),
    F15 => ("f15", "F15"),
    F16 => ("f16", "F16"),
    F17 => ("f17", "F17"),
    F18 => ("f18", "F18"),
    F19 => ("f19", "F19"),
    F20 => ("f20", "F20"),
    F21 => ("f21", "F21"),
    F22 => ("f22", "F22"),
    F23 => ("f23", "F23"),
    F24 => ("f24", "F24"),
    Minus => ("minus", "-"),
    Equal => ("equal", "="),
    LeftBracket => ("left_bracket", "["),
    RightBracket => ("right_bracket", "]"),
    Backslash => ("backslash", "\\"),
    Semicolon => ("semicolon", ";"),
    Apostrophe => ("apostrophe", "'"),
    Grave => ("grave", "`"),
    Comma => ("comma", ","),
    Dot => ("dot", "."),
    Slash => ("slash", "/"),
    Insert => ("insert", "Insert"),
    Delete => ("delete", "Delete"),
    Home => ("home", "Home"),
    End => ("end", "End"),
    PageUp => ("page_up", "PageUp"),
    PageDown => ("page_down", "PageDown"),
    Menu => ("menu", "Menu"),
    PrintScreen => ("print_screen", "PrintScreen"),
    ScrollLock => ("scroll_lock", "ScrollLock"),
    Pause => ("pause", "Pause"),
    CapsLock => ("caps_lock", "CapsLock"),
    NumLock => ("num_lock", "NumLock"),
    VolumeUp => ("volume_up", "Vol+"),
    VolumeDown => ("volume_down", "Vol-"),
    VolumeMute => ("volume_mute", "Mute"),
    PlayPause => ("play_pause", "Play/Pause"),
    NextTrack => ("next_track", "Next"),
    PrevTrack => ("prev_track", "Prev"),
);

impl fmt::Display for OutKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("permission denied: {0}")]
    PermissionDenied(String),
    #[error("input device disconnected: {0}")]
    DeviceGone(String),
    #[error("no remote control device found")]
    DeviceNotFound,
    #[error("display server unavailable: {0}")]
    DisplayUnavailable(String),
    #[error("uinput error: {0}")]
    Uinput(String),
    #[error("platform error: {0}")]
    Other(String),
}

/// Blocking raw key event source (evdev on Linux, Raw Input on Windows, CGEventTap on macOS).
pub trait InputSource: Send {
    fn device_info(&self) -> &DeviceIdentity;
    fn next_event(&mut self) -> Result<RawKeyEvent, PlatformError>;
}

/// Output injection port (uinput on Linux, SendInput on Windows, CGEventPost on macOS).
pub trait InputInjector: Send {
    fn key(&mut self, key: OutKey, state: KeyState) -> Result<(), PlatformError>;
    fn tap_combo(&mut self, keys: &[OutKey]) -> Result<(), PlatformError>;
    fn mouse_move(&mut self, dx: i32, dy: i32) -> Result<(), PlatformError>;
    fn mouse_button(&mut self, btn: MouseButton, state: KeyState) -> Result<(), PlatformError>;
    fn scroll(&mut self, dx: i32, dy: i32) -> Result<(), PlatformError>;
}

impl<T: InputInjector + ?Sized> InputInjector for Box<T> {
    fn key(&mut self, key: OutKey, state: KeyState) -> Result<(), PlatformError> {
        (**self).key(key, state)
    }
    fn tap_combo(&mut self, keys: &[OutKey]) -> Result<(), PlatformError> {
        (**self).tap_combo(keys)
    }
    fn mouse_move(&mut self, dx: i32, dy: i32) -> Result<(), PlatformError> {
        (**self).mouse_move(dx, dy)
    }
    fn mouse_button(&mut self, btn: MouseButton, state: KeyState) -> Result<(), PlatformError> {
        (**self).mouse_button(btn, state)
    }
    fn scroll(&mut self, dx: i32, dy: i32) -> Result<(), PlatformError> {
        (**self).scroll(dx, dy)
    }
}

/// Foreground window tracker (X11 EWMH on Linux, GetForegroundWindow on Windows).
pub trait ActiveWindowTracker: Send {
    fn current(&self) -> Option<WindowIdentity>;
    /// Blocks until the active window changes, or returns None if the tracker stops.
    fn next_change(&mut self) -> Option<WindowIdentity>;
}

/// Window manager control port (X11 EWMH on Linux). Never force-kills clients.
pub trait DesktopControl: Send {
    fn close_active_window(&mut self) -> Result<(), PlatformError>;
    fn close_windows_by_process(&mut self, process: &str) -> Result<(), PlatformError>;
    fn warp_pointer(&mut self, x: i32, y: i32) -> Result<(), PlatformError>;
}

impl<T: DesktopControl + ?Sized> DesktopControl for Box<T> {
    fn close_active_window(&mut self) -> Result<(), PlatformError> {
        (**self).close_active_window()
    }
    fn close_windows_by_process(&mut self, process: &str) -> Result<(), PlatformError> {
        (**self).close_windows_by_process(process)
    }
    fn warp_pointer(&mut self, x: i32, y: i32) -> Result<(), PlatformError> {
        (**self).warp_pointer(x, y)
    }
}

/// Unicode text injection port (X11 keysym remapping + XTEST on Linux).
pub trait TextInjector: Send {
    fn type_text(&mut self, text: &str) -> Result<(), PlatformError>;
}

impl<T: TextInjector + ?Sized> TextInjector for Box<T> {
    fn type_text(&mut self, text: &str) -> Result<(), PlatformError> {
        (**self).type_text(text)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceCaptureEvent {
    Started,
    Saved { path: PathBuf, duration_ms: u64 },
    Discarded { reason: String },
}

pub trait VoiceCapture: Send {
    fn set_enabled(&self, enabled: bool);
    fn shutdown(&self);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    ShowWindow,
    Quit,
}

pub trait TrayIcon: Send {
    fn set_tooltip(&self, text: &str);
    fn shutdown(&self);
}

pub trait AutoLaunch: Send {
    fn is_enabled(&self) -> bool;
    fn enable(&self) -> Result<(), PlatformError>;
    fn disable(&self) -> Result<(), PlatformError>;
}
