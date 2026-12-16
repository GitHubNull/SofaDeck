use std::sync::{Mutex, OnceLock, PoisonError};

use sofadec_platform::PlatformError;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{Atom, ClientMessageEvent, ConnectionExt, EventMask, Window};
use x11rb::rust_connection::RustConnection;

const NET_WM_STATE_REMOVE: u32 = 0;
const NET_WM_STATE_ADD: u32 = 1;
const SOURCE_APPLICATION: u32 = 1;
/// ICCCM `IconicState` value carried by `WM_CHANGE_STATE` client messages.
const ICONIC_STATE: u32 = 3;

/// Pure `_NET_WM_STATE` payload: (format, window, message type, data32).
pub fn net_wm_state_message(
    window: Window,
    net_wm_state: Atom,
    skip_taskbar: Atom,
    skip_pager: Atom,
    add: bool,
) -> (u8, Window, Atom, [u32; 5]) {
    let action = if add {
        NET_WM_STATE_ADD
    } else {
        NET_WM_STATE_REMOVE
    };
    (
        32,
        window,
        net_wm_state,
        [action, skip_taskbar, skip_pager, SOURCE_APPLICATION, 0],
    )
}

/// Pure `WM_CHANGE_STATE` payload asking the window manager to iconify.
pub fn wm_change_state_message(
    window: Window,
    wm_change_state: Atom,
) -> (u8, Window, Atom, [u32; 5]) {
    (32, window, wm_change_state, [ICONIC_STATE, 0, 0, 0, 0])
}

/// Pure `_NET_ACTIVE_WINDOW` payload: app-sourced activation without timestamp.
pub fn net_active_window_message(
    window: Window,
    net_active_window: Atom,
) -> (u8, Window, Atom, [u32; 5]) {
    (
        32,
        window,
        net_active_window,
        [SOURCE_APPLICATION, 0, 0, 0, 0],
    )
}

/// Full client-message sequence for hiding: skip-taskbar/pager, then iconify.
pub fn hide_payloads(
    window: Window,
    net_wm_state: Atom,
    skip_taskbar: Atom,
    skip_pager: Atom,
    wm_change_state: Atom,
) -> [(u8, Window, Atom, [u32; 5]); 2] {
    [
        net_wm_state_message(window, net_wm_state, skip_taskbar, skip_pager, true),
        wm_change_state_message(window, wm_change_state),
    ]
}

/// Full client-message sequence for restoring: clear skip hints, then activate.
pub fn restore_payloads(
    window: Window,
    net_wm_state: Atom,
    skip_taskbar: Atom,
    skip_pager: Atom,
    net_active_window: Atom,
) -> [(u8, Window, Atom, [u32; 5]); 2] {
    [
        net_wm_state_message(window, net_wm_state, skip_taskbar, skip_pager, false),
        net_active_window_message(window, net_active_window),
    ]
}

struct Atoms {
    net_wm_state: Atom,
    skip_taskbar: Atom,
    skip_pager: Atom,
    wm_change_state: Atom,
    net_active_window: Atom,
}

struct TrayX11 {
    conn: RustConnection,
    root: Window,
    atoms: Atoms,
}

enum State {
    Uninit,
    Failed(String),
    Ready(Box<TrayX11>),
}

fn map_x11(e: impl std::fmt::Display) -> PlatformError {
    PlatformError::DisplayUnavailable(e.to_string())
}

fn intern(conn: &RustConnection, name: &[u8]) -> Result<Atom, PlatformError> {
    conn.intern_atom(false, name)
        .map_err(map_x11)?
        .reply()
        .map(|r| r.atom)
        .map_err(map_x11)
}

fn connect() -> Result<TrayX11, PlatformError> {
    let (conn, screen_num) = RustConnection::connect(None).map_err(map_x11)?;
    let root = conn.setup().roots[screen_num].root;
    let atoms = Atoms {
        net_wm_state: intern(&conn, b"_NET_WM_STATE")?,
        skip_taskbar: intern(&conn, b"_NET_WM_STATE_SKIP_TASKBAR")?,
        skip_pager: intern(&conn, b"_NET_WM_STATE_SKIP_PAGER")?,
        wm_change_state: intern(&conn, b"WM_CHANGE_STATE")?,
        net_active_window: intern(&conn, b"_NET_ACTIVE_WINDOW")?,
    };
    Ok(TrayX11 { conn, root, atoms })
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(State::Uninit))
}

fn with_conn<T>(op: impl FnOnce(&TrayX11) -> Result<T, PlatformError>) -> Result<T, PlatformError> {
    let mut guard = state().lock().unwrap_or_else(PoisonError::into_inner);
    if matches!(*guard, State::Uninit) {
        *guard = match connect() {
            Ok(x11) => State::Ready(Box::new(x11)),
            Err(e) => State::Failed(e.to_string()),
        };
    }
    match &*guard {
        State::Ready(x11) => {
            let result = op(x11);
            if result.is_err() {
                *guard = State::Uninit;
            }
            result
        }
        State::Failed(reason) => Err(PlatformError::DisplayUnavailable(reason.clone())),
        State::Uninit => unreachable!(),
    }
}

fn send_client_message(
    x11: &TrayX11,
    (format, window, message_type, data): (u8, Window, Atom, [u32; 5]),
) -> Result<(), PlatformError> {
    let event = ClientMessageEvent::new(format, window, message_type, data);
    x11.conn
        .send_event(
            false,
            x11.root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            event,
        )
        .map_err(map_x11)?;
    Ok(())
}

/// Opens the X11 connection and interns the EWMH/ICCCM atoms ahead of time so
/// the close path only has to enqueue client messages and flush. A failed
/// prewarm is remembered and never retried with blocking round-trips.
pub fn prewarm() -> Result<(), PlatformError> {
    let mut guard = state().lock().unwrap_or_else(PoisonError::into_inner);
    if matches!(*guard, State::Uninit) {
        *guard = match connect() {
            Ok(x11) => State::Ready(Box::new(x11)),
            Err(e) => State::Failed(e.to_string()),
        };
    }
    match &*guard {
        State::Ready(_) => Ok(()),
        State::Failed(reason) => Err(PlatformError::DisplayUnavailable(reason.clone())),
        State::Uninit => unreachable!(),
    }
}

/// Removes the window from the taskbar and pager, then iconifies it so only
/// the system tray icon remains.
pub fn hide_to_tray(window: Window) -> Result<(), PlatformError> {
    with_conn(|x11| {
        for message in hide_payloads(
            window,
            x11.atoms.net_wm_state,
            x11.atoms.skip_taskbar,
            x11.atoms.skip_pager,
            x11.atoms.wm_change_state,
        ) {
            send_client_message(x11, message)?;
        }
        x11.conn.flush().map_err(map_x11)
    })
}

/// Clears the skip-taskbar/pager hints and asks the window manager to activate
/// (and therefore de-iconify) the window again, in one flushed batch so the
/// window manager observes the messages in order.
pub fn restore_from_tray(window: Window) -> Result<(), PlatformError> {
    with_conn(|x11| {
        for message in restore_payloads(
            window,
            x11.atoms.net_wm_state,
            x11.atoms.skip_taskbar,
            x11.atoms.skip_pager,
            x11.atoms.net_active_window,
        ) {
            send_client_message(x11, message)?;
        }
        x11.conn.flush().map_err(map_x11)
    })
}
