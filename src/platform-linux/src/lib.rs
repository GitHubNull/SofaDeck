#[cfg(target_os = "linux")]
pub mod asr;
#[cfg(target_os = "linux")]
pub mod atvv;
#[cfg(target_os = "linux")]
pub mod atvv_mic;
#[cfg(target_os = "linux")]
pub mod autostart;
#[cfg(target_os = "linux")]
pub mod battery;
#[cfg(target_os = "linux")]
mod evdev_source;
#[cfg(target_os = "linux")]
mod keycode_table;
#[cfg(target_os = "linux")]
pub mod opener;
#[cfg(target_os = "linux")]
pub mod single_instance;
#[cfg(target_os = "linux")]
pub mod tray;
#[cfg(target_os = "linux")]
mod uinput_sink;
#[cfg(target_os = "linux")]
pub mod update;
#[cfg(target_os = "linux")]
pub mod vmic;
#[cfg(target_os = "linux")]
pub mod voice;
#[cfg(target_os = "linux")]
mod x11_actions;
#[cfg(target_os = "linux")]
pub mod x11_text;
#[cfg(target_os = "linux")]
pub mod x11_tray;
#[cfg(target_os = "linux")]
mod x11_window;

#[cfg(target_os = "linux")]
pub use evdev_source::{EvdevSource, find_remote_nodes, sysfs_remote_identity, watch_input_nodes};
#[cfg(target_os = "linux")]
pub use keycode_table::{KeycodeTable, MAX_X11_SAFE_EVDEV_CODE, out_key_code};
#[cfg(target_os = "linux")]
pub use tray::spawn_tray_icon;
#[cfg(target_os = "linux")]
pub use uinput_sink::UinputSink;
#[cfg(target_os = "linux")]
pub use x11_actions::{
    CLOSE_WINDOWS_LIMIT, WindowMatchInfo, X11DesktopControl, process_matches,
    select_windows_to_close, wm_delete_message,
};
#[cfg(target_os = "linux")]
pub use x11_window::{X11WindowTracker, is_wayland_session, read_active_window};

#[cfg(not(target_os = "linux"))]
compile_error!("sofadec-platform-linux is only supported on Linux");
