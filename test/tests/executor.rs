use sofadec_core::Action;
use sofadec_engine::ActionExecutor;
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
fn executor_emits_ordered_press_and_reverse_release() {
    let mut exec = ActionExecutor::new(MockInjector::default());
    let action = Action::KeyCombo {
        keys: vec![OutKey::S, OutKey::LeftCtrl, OutKey::LeftShift],
    };
    exec.hold_start(&action).unwrap();
    exec.hold_end(&action).unwrap();
    let inj = exec.injector();
    assert_eq!(
        inj.calls,
        vec![
            "key:LeftCtrl:Pressed",
            "key:LeftShift:Pressed",
            "key:S:Pressed",
            "key:S:Released",
            "key:LeftShift:Released",
            "key:LeftCtrl:Released",
        ]
    );
}

#[test]
fn executor_dispatches_builtin_actions() {
    let mut exec = ActionExecutor::new(MockInjector::default());
    exec.execute_trigger(&Action::ShowDesktop).unwrap();
    exec.execute_trigger(&Action::MouseWheelUp).unwrap();
    exec.execute_trigger(&Action::MouseMove { dx: 15, dy: -5 })
        .unwrap();
    exec.execute_trigger(&Action::MouseLeftClick).unwrap();
    exec.execute_trigger(&Action::Disabled).unwrap();
    assert_eq!(
        exec.injector().calls,
        vec![
            "combo:[LeftSuper, D]",
            "scroll:0,1",
            "move:15,-5",
            "mouse:Left:Pressed",
            "mouse:Left:Released",
        ]
    );
}

#[test]
fn launch_app_rejects_empty_target() {
    let mut exec = ActionExecutor::new(MockInjector::default());
    assert!(
        exec.execute_trigger(&Action::LaunchApp {
            target: "   ".into()
        })
        .is_err()
    );
}
