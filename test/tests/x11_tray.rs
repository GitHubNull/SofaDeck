use sofadec_platform_linux::x11_tray::{
    hide_payloads, net_active_window_message, net_wm_state_message, restore_payloads,
    wm_change_state_message,
};

const WINDOW: u32 = 0x2a00001;
const NET_WM_STATE: u32 = 300;
const SKIP_TASKBAR: u32 = 301;
const SKIP_PAGER: u32 = 302;
const WM_CHANGE_STATE: u32 = 303;
const NET_ACTIVE_WINDOW: u32 = 304;

#[test]
fn net_wm_state_adds_and_removes_skip_atoms() {
    let (format, window, kind, data) =
        net_wm_state_message(WINDOW, NET_WM_STATE, SKIP_TASKBAR, SKIP_PAGER, true);
    assert_eq!(format, 32);
    assert_eq!(window, WINDOW);
    assert_eq!(kind, NET_WM_STATE);
    assert_eq!(data, [1, SKIP_TASKBAR, SKIP_PAGER, 1, 0]);

    let (_, _, _, remove_data) =
        net_wm_state_message(WINDOW, NET_WM_STATE, SKIP_TASKBAR, SKIP_PAGER, false);
    assert_eq!(remove_data, [0, SKIP_TASKBAR, SKIP_PAGER, 1, 0]);
}

#[test]
fn wm_change_state_requests_iconic_state() {
    let (format, window, kind, data) = wm_change_state_message(WINDOW, WM_CHANGE_STATE);
    assert_eq!(format, 32);
    assert_eq!(window, WINDOW);
    assert_eq!(kind, WM_CHANGE_STATE);
    assert_eq!(data, [3, 0, 0, 0, 0]);
}

#[test]
fn net_active_window_is_app_sourced_without_timestamp() {
    let (format, window, kind, data) = net_active_window_message(WINDOW, NET_ACTIVE_WINDOW);
    assert_eq!(format, 32);
    assert_eq!(window, WINDOW);
    assert_eq!(kind, NET_ACTIVE_WINDOW);
    assert_eq!(data, [1, 0, 0, 0, 0]);
}

#[test]
fn hide_payloads_skip_taskbar_before_iconifying() {
    let msgs = hide_payloads(
        WINDOW,
        NET_WM_STATE,
        SKIP_TASKBAR,
        SKIP_PAGER,
        WM_CHANGE_STATE,
    );
    assert_eq!(
        msgs.to_vec(),
        vec![
            (
                32,
                WINDOW,
                NET_WM_STATE,
                [1, SKIP_TASKBAR, SKIP_PAGER, 1, 0]
            ),
            (32, WINDOW, WM_CHANGE_STATE, [3, 0, 0, 0, 0]),
        ]
    );
}

#[test]
#[ignore = "requires an EWMH window manager on DISPLAY (e.g. an isolated Xephyr + metacity)"]
fn live_hide_and_restore_round_trip() {
    use std::time::{Duration, Instant};

    use sofadec_platform_linux::x11_tray::{hide_to_tray, prewarm, restore_from_tray};
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{
        AtomEnum, ConnectionExt, CreateWindowAux, EventMask, MapState, PropMode, WindowClass,
    };
    use x11rb::rust_connection::RustConnection;
    use x11rb::wrapper::ConnectionExt as _;

    let (conn, screen_num) = RustConnection::connect(None).unwrap();
    let screen = &conn.setup().roots[screen_num];
    let root = screen.root;
    let atom = |name: &[u8]| conn.intern_atom(false, name).unwrap().reply().unwrap().atom;
    let net_client_list = atom(b"_NET_CLIENT_LIST");
    let net_wm_state = atom(b"_NET_WM_STATE");
    let net_active_window = atom(b"_NET_ACTIVE_WINDOW");
    let skip_taskbar = atom(b"_NET_WM_STATE_SKIP_TASKBAR");
    let skip_pager = atom(b"_NET_WM_STATE_SKIP_PAGER");
    let hidden_state = atom(b"_NET_WM_STATE_HIDDEN");
    let wm_state_atom = atom(b"WM_STATE");

    let supported = conn
        .get_property(
            false,
            root,
            atom(b"_NET_SUPPORTED"),
            AtomEnum::ATOM,
            0,
            1024,
        )
        .unwrap()
        .reply()
        .unwrap();
    if supported.value.is_empty() {
        eprintln!("skipping: no EWMH window manager is running on this DISPLAY");
        return;
    }

    let get_u32_list = |window: u32, property: u32, kind: u32| -> Vec<u32> {
        conn.get_property(false, window, property, kind, 0, 1024)
            .unwrap()
            .reply()
            .unwrap()
            .value32()
            .map(|it| it.collect())
            .unwrap_or_default()
    };
    let wait_for = |timeout: Duration, cond: &mut dyn FnMut() -> bool| {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if cond() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        cond()
    };

    let win = conn.generate_id().unwrap();
    conn.create_window(
        screen.root_depth,
        win,
        root,
        20,
        20,
        240,
        120,
        0,
        WindowClass::INPUT_OUTPUT,
        screen.root_visual,
        &CreateWindowAux::new().event_mask(EventMask::STRUCTURE_NOTIFY),
    )
    .unwrap();
    conn.change_property8(
        PropMode::REPLACE,
        win,
        AtomEnum::WM_NAME,
        AtomEnum::STRING,
        b"sofadec-tray-smoke",
    )
    .unwrap();
    conn.map_window(win).unwrap();
    conn.flush().unwrap();

    let managed = wait_for(Duration::from_secs(5), &mut || {
        get_u32_list(root, net_client_list, AtomEnum::WINDOW.into()).contains(&win)
    });
    assert!(managed, "window manager did not manage the test window");

    let wm_state = || -> Option<u32> {
        conn.get_property(false, win, wm_state_atom, wm_state_atom, 0, 2)
            .unwrap()
            .reply()
            .unwrap()
            .value32()?
            .next()
    };
    let states = || get_u32_list(win, net_wm_state, AtomEnum::ATOM.into());

    prewarm().unwrap();
    hide_to_tray(win).unwrap();
    let hidden = wait_for(Duration::from_secs(3), &mut || {
        let current = states();
        wm_state() == Some(3) && current.contains(&skip_taskbar) && current.contains(&skip_pager)
    });
    assert!(
        hidden,
        "window did not hide to tray: WM_STATE={:?}, states={:?}",
        wm_state(),
        states()
    );
    let map_state = conn
        .get_window_attributes(win)
        .unwrap()
        .reply()
        .unwrap()
        .map_state;
    assert_ne!(
        map_state,
        MapState::VIEWABLE,
        "iconified window is still mapped"
    );

    restore_from_tray(win).unwrap();
    let restored = wait_for(Duration::from_secs(3), &mut || {
        let current = states();
        wm_state() == Some(1)
            && !current.contains(&skip_taskbar)
            && !current.contains(&skip_pager)
            && !current.contains(&hidden_state)
    });
    assert!(
        restored,
        "window did not restore from tray: WM_STATE={:?}, states={:?}",
        wm_state(),
        states()
    );
    let map_state = conn
        .get_window_attributes(win)
        .unwrap()
        .reply()
        .unwrap()
        .map_state;
    assert_eq!(
        map_state,
        MapState::VIEWABLE,
        "restored window is not viewable"
    );
    let active = || {
        get_u32_list(root, net_active_window, AtomEnum::WINDOW.into())
            .first()
            .copied()
    };
    assert!(
        wait_for(Duration::from_secs(3), &mut || active() == Some(win)),
        "restored window was not activated (active={:?})",
        active()
    );

    conn.destroy_window(win).unwrap();
    conn.flush().unwrap();
}

#[test]
fn restore_payloads_clear_skip_before_activating() {
    let msgs = restore_payloads(
        WINDOW,
        NET_WM_STATE,
        SKIP_TASKBAR,
        SKIP_PAGER,
        NET_ACTIVE_WINDOW,
    );
    assert_eq!(
        msgs.to_vec(),
        vec![
            (
                32,
                WINDOW,
                NET_WM_STATE,
                [0, SKIP_TASKBAR, SKIP_PAGER, 1, 0]
            ),
            (32, WINDOW, NET_ACTIVE_WINDOW, [1, 0, 0, 0, 0]),
        ]
    );
}
