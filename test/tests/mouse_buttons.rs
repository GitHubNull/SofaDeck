use std::time::Duration;

use sofadec_core::{Action, ButtonId, ButtonTrigger, CloseMode, FocusMode, KeyBindingsDoc};
use sofadec_engine::{
    ActionExecutor, COMPOSITE_APP_DELAY, COMPOSITE_STEP_DELAY, composite_step_delay,
};
use sofadec_platform::{InputInjector, KeyState, MouseButton, OutKey, PlatformError};

#[derive(Default)]
struct MockInjector {
    calls: Vec<String>,
}

impl InputInjector for MockInjector {
    fn key(&mut self, key: OutKey, state: KeyState) -> Result<(), PlatformError> {
        self.calls.push(format!("key:{key:?}:{state:?}"));
        Ok(())
    }
    fn tap_combo(&mut self, keys: &[OutKey]) -> Result<(), PlatformError> {
        self.calls.push(format!("combo:{keys:?}"));
        Ok(())
    }
    fn mouse_move(&mut self, dx: i32, dy: i32) -> Result<(), PlatformError> {
        self.calls.push(format!("move:{dx},{dy}"));
        Ok(())
    }
    fn mouse_button(&mut self, btn: MouseButton, state: KeyState) -> Result<(), PlatformError> {
        self.calls.push(format!("mouse:{btn:?}:{state:?}"));
        Ok(())
    }
    fn scroll(&mut self, dx: i32, dy: i32) -> Result<(), PlatformError> {
        self.calls.push(format!("scroll:{dx},{dy}"));
        Ok(())
    }
}

#[test]
fn new_action_kinds_round_trip_yaml() {
    let actions = vec![
        Action::MouseLeftHold,
        Action::MouseRightHold,
        Action::MouseX1Click,
        Action::MouseX2Click,
        Action::MouseX1Hold,
        Action::MouseX2Hold,
        Action::CloseApplication {
            mode: CloseMode::Current,
            target: None,
        },
        Action::CloseApplication {
            mode: CloseMode::Specified,
            target: Some("gedit".into()),
        },
        Action::FocusInput {
            mode: FocusMode::Shortcut,
            keys: vec![OutKey::LeftCtrl, OutKey::L],
            x: 0,
            y: 0,
        },
        Action::FocusInput {
            mode: FocusMode::Point,
            keys: vec![],
            x: 640,
            y: 480,
        },
    ];
    for action in actions {
        let yaml = serde_yaml::to_string(&action).unwrap();
        let parsed: Action = serde_yaml::from_str(&yaml).unwrap();
        assert_eq!(parsed, action, "round-trip failed for {yaml}");
        assert!(parsed.validate().is_ok());
    }
}

#[test]
fn malformed_new_actions_fail_closed_to_disabled() {
    let yaml = r#"
schema_version: 1
bindings:
  ok: { kind: close_application, mode: specified }
  back: { kind: close_application, mode: bogus }
  home: { kind: focus_input, mode: shortcut, keys: [] }
  menu: { kind: focus_input, mode: point, x: -5, y: 10 }
  tv: { kind: focus_input, mode: point, x: 40000, y: 10 }
  youtube: { kind: focus_input, mode: nope, keys: [f5] }
  netflix: { kind: composite, steps: [{ kind: mouse_left_hold }] }
  volume_up: { kind: composite, steps: [{ kind: focus_input, mode: shortcut, keys: [f5] }] }
  volume_down: { kind: composite, steps: [{ kind: close_application, mode: specified, target: "nemo" }, { kind: mouse_x1_click }] }
"#;
    let doc: KeyBindingsDoc = serde_yaml::from_str(yaml).unwrap();
    let b = &doc.bindings;
    assert!(!b.is_configured(ButtonId::Ok, ButtonTrigger::SingleClick));
    assert!(!b.is_configured(ButtonId::Back, ButtonTrigger::SingleClick));
    assert!(!b.is_configured(ButtonId::Home, ButtonTrigger::SingleClick));
    assert!(!b.is_configured(ButtonId::Menu, ButtonTrigger::SingleClick));
    assert!(!b.is_configured(ButtonId::Tv, ButtonTrigger::SingleClick));
    assert!(!b.is_configured(ButtonId::Youtube, ButtonTrigger::SingleClick));
    assert!(!b.is_configured(ButtonId::Netflix, ButtonTrigger::SingleClick));
    assert!(!b.is_configured(ButtonId::VolumeUp, ButtonTrigger::SingleClick));
    assert!(b.is_configured(ButtonId::VolumeDown, ButtonTrigger::SingleClick));
}

#[test]
fn mouse_holds_pair_press_and_release() {
    let mut exec = ActionExecutor::new(MockInjector::default());
    for (action, btn) in [
        (Action::MouseLeftHold, MouseButton::Left),
        (Action::MouseRightHold, MouseButton::Right),
        (Action::MouseX1Hold, MouseButton::Side),
        (Action::MouseX2Hold, MouseButton::Extra),
    ] {
        assert!(action.is_hold_only());
        exec.hold_start(&action).unwrap();
        exec.hold_end(&action).unwrap();
        assert_eq!(
            exec.injector().calls,
            vec![
                format!("mouse:{btn:?}:Pressed"),
                format!("mouse:{btn:?}:Released")
            ]
        );
        exec.injector().calls.clear();
    }
}

#[test]
fn side_clicks_and_hold_fallback_tap() {
    let mut exec = ActionExecutor::new(MockInjector::default());
    exec.execute_trigger(&Action::MouseX1Click).unwrap();
    exec.execute_trigger(&Action::MouseX2Click).unwrap();
    exec.execute_trigger(&Action::MouseLeftHold).unwrap();
    assert_eq!(
        exec.injector().calls,
        vec![
            "mouse:Side:Pressed",
            "mouse:Side:Released",
            "mouse:Extra:Pressed",
            "mouse:Extra:Released",
            "mouse:Left:Pressed",
            "mouse:Left:Released",
        ]
    );
}

#[test]
fn composite_pacing_aligns_with_motedeck() {
    assert_eq!(
        composite_step_delay(&Action::LaunchApp {
            target: "nemo".into()
        }),
        Duration::from_millis(1200)
    );
    assert_eq!(COMPOSITE_APP_DELAY, Duration::from_millis(1200));
    assert_eq!(COMPOSITE_STEP_DELAY, Duration::from_millis(120));
    assert_eq!(
        composite_step_delay(&Action::MouseX1Click),
        Duration::from_millis(120)
    );
    assert_eq!(
        composite_step_delay(&Action::CloseApplication {
            mode: CloseMode::Current,
            target: None,
        }),
        Duration::from_millis(120)
    );
}
