use std::sync::{Arc, Mutex};

use sofadec_core::{Action, CloseMode, FocusMode};
use sofadec_engine::ActionExecutor;
use sofadec_platform::{
    DesktopControl, InputInjector, KeyState, MouseButton, OutKey, PlatformError,
};
use sofadec_platform_linux::{
    CLOSE_WINDOWS_LIMIT, WindowMatchInfo, process_matches, select_windows_to_close,
    wm_delete_message,
};

#[derive(Default)]
struct MockInjector {
    calls: Vec<String>,
}

impl InputInjector for MockInjector {
    fn key(&mut self, _: OutKey, _: KeyState) -> Result<(), PlatformError> {
        Ok(())
    }
    fn tap_combo(&mut self, keys: &[OutKey]) -> Result<(), PlatformError> {
        self.calls.push(format!("combo:{keys:?}"));
        Ok(())
    }
    fn mouse_move(&mut self, _: i32, _: i32) -> Result<(), PlatformError> {
        Ok(())
    }
    fn mouse_button(&mut self, btn: MouseButton, state: KeyState) -> Result<(), PlatformError> {
        self.calls.push(format!("mouse:{btn:?}:{state:?}"));
        Ok(())
    }
    fn scroll(&mut self, _: i32, _: i32) -> Result<(), PlatformError> {
        Ok(())
    }
}

#[derive(Default)]
struct MockDesktop {
    calls: Arc<Mutex<Vec<String>>>,
}

impl DesktopControl for MockDesktop {
    fn close_active_window(&mut self) -> Result<(), PlatformError> {
        self.calls.lock().unwrap().push("close_active".into());
        Ok(())
    }
    fn close_windows_by_process(&mut self, process: &str) -> Result<(), PlatformError> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("close_proc:{process}"));
        Ok(())
    }
    fn warp_pointer(&mut self, x: i32, y: i32) -> Result<(), PlatformError> {
        self.calls.lock().unwrap().push(format!("warp:{x},{y}"));
        Ok(())
    }
}

#[test]
fn process_matches_comm_and_wm_class_fallback() {
    let live = WindowMatchInfo {
        pid_comm: Some("gedit".into()),
        wm_class: "Gedit".into(),
        wm_instance: "gedit".into(),
    };
    assert!(process_matches(&live, "GEDIT"));
    assert!(process_matches(&live, " gedit "));
    assert!(!process_matches(&live, "gedit2"));

    let no_proc = WindowMatchInfo {
        pid_comm: None,
        wm_class: "Google-chrome".into(),
        wm_instance: "google-chrome".into(),
    };
    assert!(process_matches(&no_proc, "google-chrome"));
    assert!(!process_matches(&no_proc, "chrome"));

    let suffixed_class = WindowMatchInfo {
        pid_comm: None,
        wm_class: "org.gnome.Nautilus".into(),
        wm_instance: String::new(),
    };
    assert!(process_matches(&suffixed_class, "nautilus"));
    assert!(!process_matches(&suffixed_class, "   "));
}

#[test]
fn select_windows_caps_at_ten() {
    let candidates: Vec<(u32, WindowMatchInfo)> = (1..=15)
        .map(|w| {
            let info = if w == 15 {
                WindowMatchInfo {
                    pid_comm: Some("nemo".into()),
                    ..Default::default()
                }
            } else {
                WindowMatchInfo {
                    pid_comm: Some("gedit".into()),
                    ..Default::default()
                }
            };
            (w, info)
        })
        .collect();
    let picked = select_windows_to_close(candidates, "gedit");
    assert_eq!(picked.len(), CLOSE_WINDOWS_LIMIT);
    assert_eq!(picked.first(), Some(&1));
    assert_eq!(picked.last(), Some(&10));
}

#[test]
fn wm_delete_payload_is_format_32() {
    let (format, win, protocols, data) = wm_delete_message(0x1234, 100, 101);
    assert_eq!(format, 32);
    assert_eq!(win, 0x1234);
    assert_eq!(protocols, 100);
    assert_eq!(data, [101, 0, 0, 0, 0]);
}

#[test]
fn executor_routes_close_and_focus_to_desktop_control() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut exec = ActionExecutor::new(MockInjector::default());
    exec.set_desktop_factory({
        let calls = calls.clone();
        move || {
            Ok(Box::new(MockDesktop {
                calls: calls.clone(),
            }))
        }
    });

    exec.execute_trigger(&Action::CloseApplication {
        mode: CloseMode::Current,
        target: None,
    })
    .unwrap();
    exec.execute_trigger(&Action::CloseApplication {
        mode: CloseMode::Specified,
        target: Some("gedit".into()),
    })
    .unwrap();
    exec.execute_trigger(&Action::FocusInput {
        mode: FocusMode::Point,
        keys: vec![],
        x: 120,
        y: 240,
    })
    .unwrap();
    exec.execute_trigger(&Action::FocusInput {
        mode: FocusMode::Shortcut,
        keys: vec![OutKey::LeftCtrl, OutKey::L],
        x: 0,
        y: 0,
    })
    .unwrap();

    assert_eq!(
        calls.lock().unwrap().as_slice(),
        ["close_active", "close_proc:gedit", "warp:120,240",]
    );
    assert_eq!(
        exec.injector().calls,
        vec![
            "mouse:Left:Pressed",
            "mouse:Left:Released",
            "combo:[LeftCtrl, L]",
        ]
    );
}

#[test]
fn executor_without_desktop_control_fails_gracefully() {
    let mut exec = ActionExecutor::new(MockInjector::default());
    assert!(
        exec.execute_trigger(&Action::CloseApplication {
            mode: CloseMode::Current,
            target: None,
        })
        .is_err()
    );
    assert!(
        exec.execute_trigger(&Action::CloseApplication {
            mode: CloseMode::Specified,
            target: Some("   ".into()),
        })
        .is_err()
    );
}
