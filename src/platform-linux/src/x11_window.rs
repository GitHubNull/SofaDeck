use sofadec_platform::{ActiveWindowTracker, PlatformError, WindowIdentity};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt, EventMask, GetPropertyReply, Window};
use x11rb::rust_connection::RustConnection;

struct Atoms {
    net_active_window: Atom,
    net_wm_pid: Atom,
    net_wm_name: Atom,
    utf8_string: Atom,
}

fn intern(conn: &RustConnection, name: &[u8]) -> Result<Atom, PlatformError> {
    conn.intern_atom(false, name)
        .map_err(|e| PlatformError::DisplayUnavailable(e.to_string()))?
        .reply()
        .map(|r| r.atom)
        .map_err(|e| PlatformError::DisplayUnavailable(e.to_string()))
}

fn get_prop(
    conn: &RustConnection,
    window: Window,
    prop: Atom,
    prop_type: Atom,
) -> Option<GetPropertyReply> {
    conn.get_property(false, window, prop, prop_type, 0, 256)
        .ok()?
        .reply()
        .ok()
}

pub fn is_wayland_session() -> bool {
    std::env::var("XDG_SESSION_TYPE")
        .map(|v| v == "wayland")
        .unwrap_or(false)
        || std::env::var("WAYLAND_DISPLAY")
            .map(|v| !v.is_empty())
            .unwrap_or(false)
}

fn read_active_window_with_atoms(
    conn: &RustConnection,
    root: Window,
    atoms: &Atoms,
) -> Option<WindowIdentity> {
    let reply = get_prop(conn, root, atoms.net_active_window, AtomEnum::WINDOW.into())?;
    let window = reply.value32()?.next()?;
    if window == 0 {
        return None;
    }

    let wm_class = get_prop(
        conn,
        window,
        AtomEnum::WM_CLASS.into(),
        AtomEnum::STRING.into(),
    )
    .map(|r| r.value)
    .unwrap_or_default();
    let mut parts = wm_class.split(|b| *b == 0);
    let wm_instance = parts
        .next()
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .unwrap_or_default();
    let wm_class = parts
        .next()
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .unwrap_or_else(|| wm_instance.clone());

    let pid = get_prop(conn, window, atoms.net_wm_pid, AtomEnum::CARDINAL.into())
        .and_then(|r| r.value32()?.next());

    let process = pid
        .and_then(|p| std::fs::read_to_string(format!("/proc/{p}/comm")).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| wm_instance.clone());

    let title = get_prop(conn, window, atoms.net_wm_name, atoms.utf8_string)
        .map(|r| String::from_utf8_lossy(&r.value).into_owned())
        .unwrap_or_default();

    Some(WindowIdentity {
        wm_class,
        wm_instance,
        process,
        title,
    })
}

fn load_atoms(conn: &RustConnection) -> Result<Atoms, PlatformError> {
    Ok(Atoms {
        net_active_window: intern(conn, b"_NET_ACTIVE_WINDOW")?,
        net_wm_pid: intern(conn, b"_NET_WM_PID")?,
        net_wm_name: intern(conn, b"_NET_WM_NAME")?,
        utf8_string: intern(conn, b"UTF8_STRING")?,
    })
}

pub fn read_active_window(conn: &RustConnection, root: Window) -> Option<WindowIdentity> {
    let atoms = load_atoms(conn).ok()?;
    read_active_window_with_atoms(conn, root, &atoms)
}

pub struct X11WindowTracker {
    conn: RustConnection,
    root: Window,
    atoms: Atoms,
}

impl X11WindowTracker {
    pub fn connect() -> Result<Self, PlatformError> {
        let (conn, screen_num) = RustConnection::connect(None)
            .map_err(|e| PlatformError::DisplayUnavailable(e.to_string()))?;
        let root = conn.setup().roots[screen_num].root;
        let atoms = load_atoms(&conn)?;
        conn.change_window_attributes(
            root,
            &x11rb::protocol::xproto::ChangeWindowAttributesAux::new()
                .event_mask(EventMask::PROPERTY_CHANGE),
        )
        .map_err(|e| PlatformError::DisplayUnavailable(e.to_string()))?;
        Ok(Self { conn, root, atoms })
    }
}

impl ActiveWindowTracker for X11WindowTracker {
    fn current(&self) -> Option<WindowIdentity> {
        read_active_window_with_atoms(&self.conn, self.root, &self.atoms)
    }

    fn next_change(&mut self) -> Option<WindowIdentity> {
        loop {
            match self.conn.wait_for_event() {
                Ok(Event::PropertyNotify(ev)) if ev.atom == self.atoms.net_active_window => {
                    return self.current();
                }
                Ok(_) => continue,
                Err(_) => return None,
            }
        }
    }
}
