use sofadec_platform::{DesktopControl, PlatformError};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, Window,
};
use x11rb::rust_connection::RustConnection;

use crate::x11_window::is_wayland_session;

pub const CLOSE_WINDOWS_LIMIT: usize = 10;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WindowMatchInfo {
    pub pid_comm: Option<String>,
    pub wm_class: String,
    pub wm_instance: String,
}

/// Matches MoteDeck's case-insensitive basename match: prefers the live process
/// comm, falling back to WM_CLASS / WM_INSTANCE when /proc is unreadable.
pub fn process_matches(info: &WindowMatchInfo, target: &str) -> bool {
    let target = target.trim();
    if target.is_empty() {
        return false;
    }
    if let Some(comm) = info.pid_comm.as_deref() {
        if comm.trim().eq_ignore_ascii_case(target) {
            return true;
        }
    }
    info.wm_instance.eq_ignore_ascii_case(target)
        || info.wm_class.eq_ignore_ascii_case(target)
        || info
            .wm_class
            .rsplit('.')
            .next()
            .is_some_and(|last| last.eq_ignore_ascii_case(target))
}

/// Pure WM_DELETE_WINDOW payload: (format, window, WM_PROTOCOLS atom, data32).
pub fn wm_delete_message(
    window: Window,
    wm_protocols: Atom,
    wm_delete: Atom,
) -> (u8, Window, Atom, [u32; 5]) {
    (32, window, wm_protocols, [wm_delete, 0, 0, 0, 0])
}

pub fn select_windows_to_close(
    candidates: impl IntoIterator<Item = (Window, WindowMatchInfo)>,
    target: &str,
) -> Vec<Window> {
    candidates
        .into_iter()
        .filter(|(_, info)| process_matches(info, target))
        .map(|(win, _)| win)
        .take(CLOSE_WINDOWS_LIMIT)
        .collect()
}

struct Atoms {
    net_active_window: Atom,
    net_client_list: Atom,
    net_wm_pid: Atom,
    wm_protocols: Atom,
    wm_delete_window: Atom,
}

fn intern(conn: &RustConnection, name: &[u8]) -> Result<Atom, PlatformError> {
    conn.intern_atom(false, name)
        .map_err(map_x11)?
        .reply()
        .map(|r| r.atom)
        .map_err(map_x11)
}

fn get_prop(
    conn: &RustConnection,
    window: Window,
    prop: Atom,
    prop_type: Atom,
) -> Option<x11rb::protocol::xproto::GetPropertyReply> {
    conn.get_property(false, window, prop, prop_type, 0, 256)
        .ok()?
        .reply()
        .ok()
}

fn window_match_info(conn: &RustConnection, atoms: &Atoms, window: Window) -> WindowMatchInfo {
    let pid_comm = get_prop(conn, window, atoms.net_wm_pid, AtomEnum::CARDINAL.into())
        .and_then(|r| r.value32()?.next())
        .and_then(|pid| std::fs::read_to_string(format!("/proc/{pid}/comm")).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let raw_class = get_prop(
        conn,
        window,
        AtomEnum::WM_CLASS.into(),
        AtomEnum::STRING.into(),
    )
    .map(|r| r.value)
    .unwrap_or_default();
    let mut parts = raw_class.split(|b| *b == 0);
    let wm_instance = parts
        .next()
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .unwrap_or_default();
    let wm_class = parts
        .next()
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .unwrap_or_default();

    WindowMatchInfo {
        pid_comm,
        wm_class,
        wm_instance,
    }
}

fn map_x11(e: impl std::fmt::Display) -> PlatformError {
    PlatformError::DisplayUnavailable(e.to_string())
}

pub struct X11DesktopControl {
    conn: RustConnection,
    root: Window,
    atoms: Atoms,
}

impl X11DesktopControl {
    pub fn connect() -> Result<Self, PlatformError> {
        if is_wayland_session() {
            return Err(PlatformError::DisplayUnavailable(
                "Wayland session is not supported".into(),
            ));
        }
        let (conn, screen_num) = RustConnection::connect(None).map_err(map_x11)?;
        let root = conn.setup().roots[screen_num].root;
        let atoms = Atoms {
            net_active_window: intern(&conn, b"_NET_ACTIVE_WINDOW")?,
            net_client_list: intern(&conn, b"_NET_CLIENT_LIST")?,
            net_wm_pid: intern(&conn, b"_NET_WM_PID")?,
            wm_protocols: intern(&conn, b"WM_PROTOCOLS")?,
            wm_delete_window: intern(&conn, b"WM_DELETE_WINDOW")?,
        };
        Ok(Self { conn, root, atoms })
    }

    fn send_wm_delete(&self, window: Window) -> Result<(), PlatformError> {
        let (format, win, protocols, data) =
            wm_delete_message(window, self.atoms.wm_protocols, self.atoms.wm_delete_window);
        let event = ClientMessageEvent::new(format, win, protocols, data);
        self.conn
            .send_event(false, window, EventMask::NO_EVENT, event)
            .map_err(map_x11)?;
        self.conn.flush().map_err(map_x11)
    }
}

impl DesktopControl for X11DesktopControl {
    fn close_active_window(&mut self) -> Result<(), PlatformError> {
        let window = get_prop(
            &self.conn,
            self.root,
            self.atoms.net_active_window,
            AtomEnum::WINDOW.into(),
        )
        .and_then(|r| r.value32()?.next())
        .filter(|w| *w != 0)
        .ok_or_else(|| PlatformError::DisplayUnavailable("no active X11 window".into()))?;
        self.send_wm_delete(window)
    }

    fn close_windows_by_process(&mut self, process: &str) -> Result<(), PlatformError> {
        let windows: Vec<Window> = get_prop(
            &self.conn,
            self.root,
            self.atoms.net_client_list,
            AtomEnum::WINDOW.into(),
        )
        .and_then(|r| r.value32().map(|it| it.collect()))
        .unwrap_or_default();
        let candidates: Vec<(Window, WindowMatchInfo)> = windows
            .into_iter()
            .map(|w| {
                let info = window_match_info(&self.conn, &self.atoms, w);
                (w, info)
            })
            .collect();
        let targets = select_windows_to_close(candidates, process);
        if targets.is_empty() {
            return Err(PlatformError::Other(format!(
                "未找到匹配「{process}」的窗口"
            )));
        }
        for window in targets {
            self.send_wm_delete(window)?;
        }
        Ok(())
    }

    fn warp_pointer(&mut self, x: i32, y: i32) -> Result<(), PlatformError> {
        let x = i16::try_from(x).map_err(|_| PlatformError::Other("x 坐标超出范围".into()))?;
        let y = i16::try_from(y).map_err(|_| PlatformError::Other("y 坐标超出范围".into()))?;
        self.conn
            .warp_pointer(x11rb::NONE, self.root, 0, 0, 0, 0, x, y)
            .map_err(map_x11)?;
        self.conn.flush().map_err(map_x11)
    }
}
