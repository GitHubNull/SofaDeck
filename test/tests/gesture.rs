use std::time::{Duration, Instant};

use sofadec_core::{Action, ButtonBindings, ButtonId, ButtonTrigger, GestureEffect, GestureEngine};
use sofadec_platform::OutKey;

fn base() -> Instant {
    Instant::now()
}

#[test]
fn single_click_key_holds_until_release() {
    let mut bindings = ButtonBindings::default_bindings();
    let mut engine = GestureEngine::new();
    let t0 = base();

    let fx = engine.press(ButtonId::Ok, &bindings, t0);
    assert_eq!(
        fx,
        vec![GestureEffect::HoldStart(ButtonId::Ok, Action::Return)]
    );
    assert!(engine.poll(t0 + Duration::from_millis(200)).is_empty());
    let fx = engine.release(ButtonId::Ok, t0 + Duration::from_millis(200));
    assert_eq!(
        fx,
        vec![GestureEffect::HoldEnd(ButtonId::Ok, Action::Return)]
    );

    // Repeat edges from evdev are no-ops while held.
    engine.press(ButtonId::Up, &bindings, t0);
    assert!(engine.poll(t0 + Duration::from_millis(600)).is_empty());
    bindings.set(
        ButtonId::Up,
        ButtonTrigger::DoubleClick,
        Some(Action::ShowDesktop),
    );
    let fx = engine.press(ButtonId::Up, &bindings, t0 + Duration::from_millis(650));
    assert!(
        fx.is_empty(),
        "second physical edge while already held must not re-fire"
    );
}

#[test]
fn single_click_non_key_action_fires_once_on_press() {
    let mut bindings = ButtonBindings::default();
    bindings.set(
        ButtonId::Ok,
        ButtonTrigger::SingleClick,
        Some(Action::MouseLeftClick),
    );
    let mut engine = GestureEngine::new();
    let t0 = base();

    let fx = engine.press(ButtonId::Ok, &bindings, t0);
    assert_eq!(
        fx,
        vec![GestureEffect::Trigger(
            ButtonId::Ok,
            ButtonTrigger::SingleClick
        )]
    );
    assert!(engine.poll(t0 + Duration::from_millis(1000)).is_empty());
    assert!(
        engine
            .release(ButtonId::Ok, t0 + Duration::from_millis(1000))
            .is_empty()
    );
}

#[test]
fn unconfigured_button_does_nothing() {
    let bindings = ButtonBindings::default();
    let mut engine = GestureEngine::new();
    let t0 = base();
    assert!(engine.press(ButtonId::Mic, &bindings, t0).is_empty());
    assert!(engine.release(ButtonId::Mic, t0).is_empty());
}

#[test]
fn double_click_within_window_triggers_double() {
    let mut bindings = ButtonBindings::default_bindings();
    bindings.set(
        ButtonId::Ok,
        ButtonTrigger::DoubleClick,
        Some(Action::MouseLeftClick),
    );
    let mut engine = GestureEngine::new();
    let t0 = base();

    let fx = engine.press(ButtonId::Ok, &bindings, t0);
    assert!(fx.is_empty());
    let fx = engine.release(ButtonId::Ok, t0 + Duration::from_millis(80));
    assert!(
        fx.is_empty(),
        "single click must be delayed when double click is configured"
    );

    let fx = engine.press(ButtonId::Ok, &bindings, t0 + Duration::from_millis(200));
    assert!(fx.is_empty());
    let fx = engine.release(ButtonId::Ok, t0 + Duration::from_millis(250));
    assert_eq!(
        fx,
        vec![GestureEffect::Trigger(
            ButtonId::Ok,
            ButtonTrigger::DoubleClick
        )]
    );
    assert!(engine.poll(t0 + Duration::from_secs(1)).is_empty());
}

#[test]
fn double_click_timeout_fires_single_click() {
    let mut bindings = ButtonBindings::default_bindings();
    bindings.set(
        ButtonId::Back,
        ButtonTrigger::DoubleClick,
        Some(Action::Return),
    );
    let mut engine = GestureEngine::new();
    let t0 = base();

    engine.press(ButtonId::Back, &bindings, t0);
    engine.release(ButtonId::Back, t0 + Duration::from_millis(50));
    assert!(engine.poll(t0 + Duration::from_millis(299)).is_empty());
    let fx = engine.poll(t0 + Duration::from_millis(350));
    assert_eq!(
        fx,
        vec![GestureEffect::Trigger(
            ButtonId::Back,
            ButtonTrigger::SingleClick
        )]
    );
}

#[test]
fn long_press_fires_at_550ms_and_suppresses_single_click() {
    let mut bindings = ButtonBindings::default_bindings();
    bindings.set(
        ButtonId::Menu,
        ButtonTrigger::LongPress,
        Some(Action::LaunchApp {
            target: "xterm".into(),
        }),
    );
    let mut engine = GestureEngine::new();
    let t0 = base();

    engine.press(ButtonId::Menu, &bindings, t0);
    assert!(engine.poll(t0 + Duration::from_millis(549)).is_empty());
    let fx = engine.poll(t0 + Duration::from_millis(550));
    assert_eq!(
        fx,
        vec![GestureEffect::Trigger(
            ButtonId::Menu,
            ButtonTrigger::LongPress
        )]
    );
    assert!(
        engine
            .release(ButtonId::Menu, t0 + Duration::from_millis(700))
            .is_empty()
    );
}

#[test]
fn quick_release_before_long_press_fires_single_click() {
    let mut bindings = ButtonBindings::default_bindings();
    bindings.set(
        ButtonId::Menu,
        ButtonTrigger::LongPress,
        Some(Action::Return),
    );
    let mut engine = GestureEngine::new();
    let t0 = base();

    engine.press(ButtonId::Menu, &bindings, t0);
    let fx = engine.release(ButtonId::Menu, t0 + Duration::from_millis(200));
    assert_eq!(
        fx,
        vec![GestureEffect::Trigger(
            ButtonId::Menu,
            ButtonTrigger::SingleClick
        )]
    );
    assert!(engine.poll(t0 + Duration::from_millis(1000)).is_empty());
}

#[test]
fn second_press_held_triggers_long_press_instead_of_double() {
    let mut bindings = ButtonBindings::default_bindings();
    bindings.set(
        ButtonId::Tv,
        ButtonTrigger::DoubleClick,
        Some(Action::Return),
    );
    bindings.set(ButtonId::Tv, ButtonTrigger::LongPress, Some(Action::Escape));
    let mut engine = GestureEngine::new();
    let t0 = base();

    engine.press(ButtonId::Tv, &bindings, t0);
    engine.release(ButtonId::Tv, t0 + Duration::from_millis(60));
    engine.press(ButtonId::Tv, &bindings, t0 + Duration::from_millis(120));
    assert!(engine.poll(t0 + Duration::from_millis(669)).is_empty());
    let fx = engine.poll(t0 + Duration::from_millis(670));
    assert_eq!(
        fx,
        vec![GestureEffect::Trigger(
            ButtonId::Tv,
            ButtonTrigger::LongPress
        )]
    );
    assert!(
        engine
            .release(ButtonId::Tv, t0 + Duration::from_millis(800))
            .is_empty()
    );
}

#[test]
fn buttons_track_independently() {
    let mut bindings = ButtonBindings::default_bindings();
    bindings.set(
        ButtonId::Left,
        ButtonTrigger::LongPress,
        Some(Action::Return),
    );
    let mut engine = GestureEngine::new();
    let t0 = base();

    let fx = engine.press(ButtonId::Up, &bindings, t0);
    assert_eq!(
        fx,
        vec![GestureEffect::HoldStart(ButtonId::Up, Action::ArrowUp)]
    );
    engine.press(ButtonId::Left, &bindings, t0 + Duration::from_millis(100));
    assert!(
        engine.poll(t0 + Duration::from_millis(649)).is_empty(),
        "Left long timer not due yet"
    );
    let fx = engine.poll(t0 + Duration::from_millis(650));
    assert_eq!(
        fx,
        vec![GestureEffect::Trigger(
            ButtonId::Left,
            ButtonTrigger::LongPress
        )]
    );
    let fx = engine.release(ButtonId::Up, t0 + Duration::from_millis(700));
    assert_eq!(
        fx,
        vec![GestureEffect::HoldEnd(ButtonId::Up, Action::ArrowUp)]
    );
}

#[test]
fn hold_watchdog_releases_stuck_key_and_blocks_until_release() {
    let bindings = ButtonBindings::default_bindings();
    let mut engine = GestureEngine::new();
    let t0 = base();

    engine.press(ButtonId::Ok, &bindings, t0);
    let fx = engine.poll(t0 + Duration::from_secs(10));
    assert_eq!(
        fx,
        vec![GestureEffect::HoldEnd(ButtonId::Ok, Action::Return)]
    );
    assert!(
        engine
            .press(ButtonId::Ok, &bindings, t0 + Duration::from_secs(11))
            .is_empty()
    );
    assert!(
        engine
            .release(ButtonId::Ok, t0 + Duration::from_secs(12))
            .is_empty()
    );
    let fx = engine.press(ButtonId::Ok, &bindings, t0 + Duration::from_secs(13));
    assert_eq!(
        fx,
        vec![GestureEffect::HoldStart(ButtonId::Ok, Action::Return)]
    );
}

#[test]
fn mouse_move_repeats_while_held() {
    let mut bindings = ButtonBindings::default();
    let action = Action::MouseMove { dx: 20, dy: 0 };
    bindings.set(
        ButtonId::Right,
        ButtonTrigger::SingleClick,
        Some(action.clone()),
    );
    let mut engine = GestureEngine::new();
    let t0 = base();

    assert_eq!(
        engine.press(ButtonId::Right, &bindings, t0),
        vec![GestureEffect::Trigger(
            ButtonId::Right,
            ButtonTrigger::SingleClick
        )]
    );
    assert!(engine.poll(t0 + Duration::from_millis(49)).is_empty());
    assert_eq!(
        engine.poll(t0 + Duration::from_millis(51)),
        vec![GestureEffect::Trigger(
            ButtonId::Right,
            ButtonTrigger::SingleClick
        )]
    );
    assert_eq!(
        engine.poll(t0 + Duration::from_millis(102)),
        vec![GestureEffect::Trigger(
            ButtonId::Right,
            ButtonTrigger::SingleClick
        )]
    );
    assert!(
        engine
            .release(ButtonId::Right, t0 + Duration::from_millis(110))
            .is_empty()
    );
    assert!(engine.poll(t0 + Duration::from_millis(300)).is_empty());
}

#[test]
fn reset_and_config_change_mid_hold_still_release_original_key() {
    let mut bindings = ButtonBindings::default();
    let first = Action::KeyCombo {
        keys: vec![OutKey::LeftCtrl, OutKey::K],
    };
    let second = Action::KeyCombo {
        keys: vec![OutKey::LeftAlt, OutKey::F4],
    };
    bindings.set(
        ButtonId::Ok,
        ButtonTrigger::SingleClick,
        Some(first.clone()),
    );
    let mut engine = GestureEngine::new();
    let t0 = base();

    assert_eq!(
        engine.press(ButtonId::Ok, &bindings, t0),
        vec![GestureEffect::HoldStart(ButtonId::Ok, first.clone())]
    );
    bindings.set(ButtonId::Ok, ButtonTrigger::SingleClick, Some(second));
    let fx = engine.reset();
    assert_eq!(fx, vec![GestureEffect::HoldEnd(ButtonId::Ok, first)]);
    assert!(engine.poll(t0 + Duration::from_secs(20)).is_empty());
}
