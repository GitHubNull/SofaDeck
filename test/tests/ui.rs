use gpui_kit::{AppContext as _, Modifiers, TestAppContext, px, size};
use sofadec_app::app::{DeckApp, EditingScope};
use sofadec_app::pages::buttons::binding_key_id;
use sofadec_core::{Action, AppProfile, ButtonId, ButtonTrigger, ConfigStore};
use sofadec_engine::EngineEvent;
use sofadec_platform::{OutKey, WindowIdentity};

fn draw(cx: &mut gpui_kit::VisualTestContext) {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.draw(cx).clear(cx);
    });
}

fn click_selector(cx: &mut gpui_kit::VisualTestContext, selector: &'static str) {
    draw(cx);
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing debug selector: {selector}"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    draw(cx);
}

fn pump(cx: &mut gpui_kit::VisualTestContext) {
    cx.cx.run_until_parked();
    cx.background_executor.run_until_parked();
    draw(cx);
    cx.cx.run_until_parked();
}

fn scroll_to_selector(
    cx: &mut gpui_kit::VisualTestContext,
    view: &gpui_kit::Entity<DeckApp>,
    selector: &'static str,
) {
    for _ in 0..4 {
        draw(cx);
        let Some(bounds) = cx.debug_bounds(selector) else {
            return;
        };
        let center_y = f32::from(bounds.origin.y) + f32::from(bounds.size.height) / 2.0;
        if (90.0..620.0).contains(&center_y) {
            return;
        }
        let (current, max_y) = view.read_with(cx, |app, _| {
            (app.scroll.offset().y, app.scroll.max_offset().y)
        });
        let mut target = current - px(center_y - 300.0);
        if target < -max_y {
            target = -max_y;
        }
        view.update(cx, |app, _| {
            app.scroll.set_offset(gpui_kit::point(px(0.), target));
        });
    }
    draw(cx);
}

fn init_window(
    cx: &mut TestAppContext,
    store: ConfigStore,
) -> (gpui_kit::Entity<DeckApp>, &mut gpui_kit::VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
    });
    let mut deck_slot = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        cx.set_reduce_motion(true);
        let view = cx.new(|cx| DeckApp::with_store(window, cx, Some(store), false));
        deck_slot = Some(view.clone());
        gpui_kit::component::Root::new(view, window, cx)
    });
    let view = deck_slot.unwrap();
    cx.simulate_resize(size(px(980.), px(680.)));
    draw(cx);
    (view, cx)
}

#[gpui_kit::test]
fn tab_navigation_and_remote_key_selection(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (view, cx) = init_window(cx, store);

    assert_eq!(view.read_with(cx, |app, _| app.tab), 0);

    click_selector(cx, "tab-buttons");
    assert_eq!(view.read_with(cx, |app, _| app.tab), 1);

    click_selector(cx, "remote-key-VolumeUp");
    assert_eq!(
        view.read_with(cx, |app, _| app.selected_button),
        ButtonId::VolumeUp
    );

    click_selector(cx, "tab-profiles");
    assert_eq!(view.read_with(cx, |app, _| app.tab), 2);

    click_selector(cx, "tab-settings");
    assert_eq!(view.read_with(cx, |app, _| app.tab), 3);

    click_selector(cx, "tab-about");
    assert_eq!(view.read_with(cx, |app, _| app.tab), 4);

    click_selector(cx, "tab-device");
    assert_eq!(view.read_with(cx, |app, _| app.tab), 0);
}

#[gpui_kit::test]
fn physical_action_event_selects_and_highlights_remote_key(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (view, cx) = init_window(cx, store);

    click_selector(cx, "tab-buttons");
    click_selector(cx, "remote-key-VolumeUp");
    assert_eq!(
        view.read_with(cx, |app, _| app.selected_button),
        ButtonId::VolumeUp
    );

    view.update(cx, |app, cx| {
        app.on_engine_event(EngineEvent::ActionExecuted {
            button: ButtonId::Tv,
            label: "切换应用".into(),
        });
        cx.notify();
    });
    draw(cx);

    assert_eq!(
        view.read_with(cx, |app, _| app.selected_button),
        ButtonId::Tv
    );
    assert_eq!(
        view.read_with(cx, |app, _| app.last_action.clone()),
        Some("切换应用".to_owned())
    );
}

#[gpui_kit::test]
fn remote_highlight_dpad_arc_and_zero_layout_shift(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (_view, cx) = init_window(cx, store);
    click_selector(cx, "tab-buttons");

    assert!(cx.debug_bounds("remote-dpad-highlight").is_none());
    let dpad_before = cx.debug_bounds("remote-dpad").expect("dpad bounds");
    let ok_before = cx.debug_bounds("remote-key-Ok").expect("ok bounds");

    for (selector, button) in [
        ("remote-key-Up", ButtonId::Up),
        ("remote-key-Right", ButtonId::Right),
        ("remote-key-Down", ButtonId::Down),
        ("remote-key-Left", ButtonId::Left),
    ] {
        let before = cx.debug_bounds(selector).expect("direction bounds");
        click_selector(cx, selector);
        let after = cx
            .debug_bounds(selector)
            .expect("direction bounds after select");
        assert_eq!(before, after, "selecting {button:?} must not shift layout");
        let arc = cx
            .debug_bounds("remote-dpad-highlight")
            .unwrap_or_else(|| panic!("expected D-pad arc for {button:?}"));
        assert_eq!(arc.size.width, px(144.));
        assert_eq!(arc.size.height, px(144.));
    }

    click_selector(cx, "remote-key-Ok");
    assert!(cx.debug_bounds("remote-dpad-highlight").is_none());
    assert_eq!(cx.debug_bounds("remote-dpad").unwrap(), dpad_before);
    assert_eq!(cx.debug_bounds("remote-key-Ok").unwrap(), ok_before);
}

#[gpui_kit::test]
fn profile_dialog_prefills_current_window_and_persists(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (view, cx) = init_window(cx, store.clone());

    view.update(cx, |app, cx| {
        app.set_current_window(Some(WindowIdentity {
            process: "google-chrome".into(),
            wm_class: "Google-chrome".into(),
            wm_instance: "google-chrome".into(),
            title: "Example".into(),
        }));
        app.set_current_window(Some(WindowIdentity {
            process: "sofadec-app".into(),
            wm_class: "sofadec-app".into(),
            wm_instance: "sofadec-app".into(),
            title: "SofaDeck".into(),
        }));
        app.tab = 2;
        cx.notify();
    });

    click_selector(cx, "add-current-window");
    assert!(
        cx.debug_bounds("dialog-0").is_some(),
        "profile dialog should open"
    );
    assert!(
        cx.debug_bounds("dialog-ok").is_some(),
        "profile dialog should render a visible save button"
    );

    click_selector(cx, "dialog-ok");
    cx.update(|_, _| {});
    cx.background_executor.run_until_parked();
    draw(cx);

    let saved = store.load_profiles().unwrap();
    assert_eq!(saved.profiles.len(), 1);
    assert_eq!(saved.profiles[0].name, "google-chrome");
    assert_eq!(saved.profiles[0].match_exe, vec!["google-chrome"]);
    assert_eq!(saved.profiles[0].match_wm_class, vec!["Google-chrome"]);
    assert!(saved.profiles[0].enabled);

    view.update(cx, |app, _| {
        app.current_window = Some(WindowIdentity {
            process: "google-chrome".into(),
            wm_class: "Google-chrome".into(),
            wm_instance: "google-chrome".into(),
            title: "Other tab".into(),
        });
        let router = app.active_router();
        assert_eq!(
            router.active_profile().map(|p| p.name.as_str()),
            Some("google-chrome")
        );
    });
}

#[gpui_kit::test]
fn action_editor_opens_and_escape_closes_without_saving(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (view, cx) = init_window(cx, store.clone());

    view.update(cx, |app, cx| {
        app.tab = 1;
        app.selected_button = ButtonId::Youtube;
        cx.notify();
    });

    let selector: &'static str = Box::leak(
        format!(
            "edit-binding-{}",
            binding_key_id(ButtonId::Youtube, ButtonTrigger::SingleClick)
        )
        .into_boxed_str(),
    );
    click_selector(cx, selector);
    assert!(
        cx.debug_bounds("dialog-0").is_some(),
        "action editor dialog should open"
    );

    cx.simulate_keystrokes("escape");
    cx.background_executor.run_until_parked();
    draw(cx);
    assert!(
        cx.debug_bounds("dialog-0").is_none(),
        "escape should close dialog"
    );

    let saved = store.load_key_bindings().unwrap();
    assert_eq!(
        saved
            .bindings
            .action_for(ButtonId::Youtube, ButtonTrigger::SingleClick),
        None
    );

    click_selector(cx, selector);
    click_selector(cx, "dialog-cancel");
    cx.background_executor.run_until_parked();
    draw(cx);
    assert!(
        cx.debug_bounds("dialog-0").is_none(),
        "cancel button should close dialog without saving"
    );
    let saved = store.load_key_bindings().unwrap();
    assert_eq!(
        saved
            .bindings
            .action_for(ButtonId::Youtube, ButtonTrigger::SingleClick),
        None
    );
}

#[gpui_kit::test]
fn action_editor_select_and_save_persists_binding(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (_view, cx) = init_window(cx, store.clone());
    click_selector(cx, "tab-buttons");
    click_selector(cx, "remote-key-Mic");

    let selector: &'static str = Box::leak(
        format!(
            "edit-binding-{}",
            binding_key_id(ButtonId::Mic, ButtonTrigger::SingleClick)
        )
        .into_boxed_str(),
    );
    click_selector(cx, selector);
    assert!(
        cx.debug_bounds("dialog-ok").is_some(),
        "action editor must render a visible save button"
    );
    assert!(cx.debug_bounds("dialog-cancel").is_some());

    click_selector(cx, "action-preset-select");
    cx.simulate_keystrokes("down down down down down down down down down enter");
    cx.background_executor.run_until_parked();
    draw(cx);

    click_selector(cx, "dialog-ok");
    cx.background_executor.run_until_parked();
    draw(cx);
    assert!(
        cx.debug_bounds("dialog-0").is_none(),
        "clicking save should close the dialog"
    );

    let saved = store.load_key_bindings().unwrap();
    assert_eq!(
        saved
            .bindings
            .action_for(ButtonId::Mic, ButtonTrigger::SingleClick),
        Some(&Action::ContextMenu)
    );

    // Re-opening and saving without touching the dropdown must keep the current binding.
    click_selector(cx, selector);
    click_selector(cx, "dialog-ok");
    cx.background_executor.run_until_parked();
    draw(cx);
    let saved = store.load_key_bindings().unwrap();
    assert_eq!(
        saved
            .bindings
            .action_for(ButtonId::Mic, ButtonTrigger::SingleClick),
        Some(&Action::ContextMenu)
    );
}

#[gpui_kit::test]
fn long_press_editor_exposes_mouse_hold_but_single_click_hides_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (_view, cx) = init_window(cx, store.clone());
    click_selector(cx, "tab-buttons");
    click_selector(cx, "remote-key-Mic");

    let long_selector: &'static str = Box::leak(
        format!(
            "edit-binding-{}",
            binding_key_id(ButtonId::Mic, ButtonTrigger::LongPress)
        )
        .into_boxed_str(),
    );
    click_selector(cx, long_selector);
    click_selector(cx, "action-preset-select");
    // Index 23 is MouseLeftHold when long-press presets are visible.
    let downs = std::iter::repeat_n("down", 23)
        .collect::<Vec<_>>()
        .join(" ");
    cx.simulate_keystrokes(&format!("{downs} enter"));
    cx.background_executor.run_until_parked();
    draw(cx);
    click_selector(cx, "dialog-ok");
    cx.background_executor.run_until_parked();
    draw(cx);

    let saved = store.load_key_bindings().unwrap();
    assert_eq!(
        saved
            .bindings
            .action_for(ButtonId::Mic, ButtonTrigger::LongPress),
        Some(&Action::MouseLeftHold)
    );
    assert!(
        !saved
            .bindings
            .is_configured(ButtonId::Mic, ButtonTrigger::SingleClick)
    );

    // In single-click mode the 4 hold presets are filtered out, shifting index 22
    // to CloseApplication::Current.
    let single_selector: &'static str = Box::leak(
        format!(
            "edit-binding-{}",
            binding_key_id(ButtonId::Mic, ButtonTrigger::SingleClick)
        )
        .into_boxed_str(),
    );
    click_selector(cx, single_selector);
    click_selector(cx, "action-preset-select");
    cx.simulate_keystrokes(&format!("{downs} enter"));
    cx.background_executor.run_until_parked();
    draw(cx);
    click_selector(cx, "dialog-ok");
    cx.background_executor.run_until_parked();
    draw(cx);

    let saved = store.load_key_bindings().unwrap();
    assert_eq!(
        saved
            .bindings
            .action_for(ButtonId::Mic, ButtonTrigger::SingleClick),
        Some(&Action::CloseApplication {
            mode: sofadec_core::CloseMode::Current,
            target: None,
        })
    );
}

#[gpui_kit::test]
fn profile_override_and_global_binding_persist_independently(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (view, cx) = init_window(cx, store.clone());

    cx.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.set_binding(
                ButtonId::Youtube,
                ButtonTrigger::SingleClick,
                Some(Action::KeyCombo {
                    keys: vec![OutKey::LeftCtrl, OutKey::C],
                }),
                window,
                cx,
            );

            app.profiles.profiles.push(AppProfile {
                id: "p1".into(),
                name: "终端".into(),
                enabled: true,
                match_exe: vec!["gnome-terminal".into()],
                match_wm_class: vec![],
                overrides: Default::default(),
            });
            app.scope = EditingScope::Profile(0);
            app.set_binding(
                ButtonId::Youtube,
                ButtonTrigger::SingleClick,
                Some(Action::LaunchApp {
                    target: "htop".into(),
                }),
                window,
                cx,
            );
        });
    });

    let saved_profiles = store.load_profiles().unwrap();
    assert_eq!(saved_profiles.profiles.len(), 1);
    assert_eq!(
        saved_profiles.profiles[0]
            .overrides
            .action_for(ButtonId::Youtube, ButtonTrigger::SingleClick),
        Some(&Action::LaunchApp {
            target: "htop".into()
        })
    );

    let global = store.load_key_bindings().unwrap();
    assert_eq!(
        global
            .bindings
            .action_for(ButtonId::Youtube, ButtonTrigger::SingleClick),
        Some(&Action::KeyCombo {
            keys: vec![OutKey::LeftCtrl, OutKey::C]
        })
    );

    view.update(cx, |app, _| {
        let win = WindowIdentity {
            process: "gnome-terminal".into(),
            wm_class: "Gnome-terminal".into(),
            wm_instance: "gnome-terminal".into(),
            title: "Shell".into(),
        };
        let mut router = sofadec_core::Router::new(app.bindings.clone(), app.profiles.clone());
        router.set_window(Some(win));
        assert_eq!(
            router.action_for(ButtonId::Youtube, ButtonTrigger::SingleClick),
            Some(Action::LaunchApp {
                target: "htop".into()
            })
        );

        router.set_window(Some(WindowIdentity {
            process: "google-chrome".into(),
            wm_class: "Google-chrome".into(),
            wm_instance: "google-chrome".into(),
            title: "Browser".into(),
        }));
        assert_eq!(
            router.action_for(ButtonId::Youtube, ButtonTrigger::SingleClick),
            Some(Action::KeyCombo {
                keys: vec![OutKey::LeftCtrl, OutKey::C]
            })
        );
    });
}

#[gpui_kit::test]
fn remote_diagram_bottom_chin_matches_real_hardware(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (_view, cx) = init_window(cx, store);
    click_selector(cx, "tab-buttons");

    let body = cx.debug_bounds("remote-body").expect("remote body bounds");
    let power = cx.debug_bounds("remote-key-Power").expect("power bounds");
    let input = cx
        .debug_bounds("remote-key-Tv")
        .expect("tv (input source) bounds");
    assert!(
        cx.debug_bounds("remote-key-InputSwitch").is_none(),
        "physical input-source button emits KEY_TV and must bind to ButtonId::Tv"
    );

    let body_bottom = body.origin.y + body.size.height;
    let power_chin = body_bottom - (power.origin.y + power.size.height);
    let input_chin = body_bottom - (input.origin.y + input.size.height);

    assert_eq!(body.size.width, px(164.));
    // 124px bottom padding + 1px outer border stroke; physical remote is 122mm x 38mm (~3.21).
    assert_eq!(power_chin, px(125.));
    assert_eq!(input_chin, px(125.));
    assert!(
        power_chin > px(82.),
        "bottom buttons must sit above the semicircular bottom cap"
    );
    let aspect = body.size.height / body.size.width;
    assert!(
        (3.1..=3.25).contains(&aspect),
        "remote body aspect ratio {aspect} should match the slender physical remote (~3.21)"
    );

    for selector in [
        "remote-key-Back",
        "remote-key-Mic",
        "remote-key-Home",
        "remote-key-VolumeMute",
    ] {
        let key = cx.debug_bounds(selector).expect("middle round key bounds");
        assert_eq!(
            key.size.width,
            px(52.),
            "{selector} diameter should match the physical ~32% body-width ratio"
        );
    }
}

#[gpui_kit::test]
fn dpad_ring_is_concentric_with_remote_top_cap(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (_view, cx) = init_window(cx, store);
    click_selector(cx, "tab-buttons");

    let body = cx.debug_bounds("remote-body").expect("remote body bounds");
    let dpad = cx.debug_bounds("remote-dpad").expect("dpad bounds");

    assert_eq!(
        dpad.size.width, dpad.size.height,
        "dpad must stay a true circle rather than shrinking into an ellipse"
    );
    assert!(
        (dpad.center().x - body.center().x).abs() <= px(0.5),
        "dpad and body must share the same horizontal center"
    );
    let cap_center_y = body.origin.y + body.size.width / 2.;
    assert!(
        (dpad.center().y - cap_center_y).abs() <= px(0.5),
        "dpad center {} must coincide with the top semicircle center {cap_center_y} for uniform curvature",
        dpad.center().y
    );
}

#[gpui_kit::test]
fn youtube_and_netflix_labels_fit_inside_circles(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (_view, cx) = init_window(cx, store);
    click_selector(cx, "tab-buttons");

    for (key, label) in [
        ("remote-key-Youtube", "remote-label-Youtube"),
        ("remote-key-Netflix", "remote-label-Netflix"),
    ] {
        let circle = cx.debug_bounds(key).expect("circle button bounds");
        let text = cx.debug_bounds(label).expect("label bounds");
        assert_eq!(circle.size.width, px(52.));
        assert_eq!(circle.size.height, px(52.));
        assert!(
            text.size.height < px(20.),
            "{label} wrapped onto multiple lines: {:?}",
            text.size
        );
        assert!(
            text.size.width <= px(44.),
            "{label} width {:?} exceeds comfortable chord inside 52px circle",
            text.size.width
        );
        assert!((text.center().x - circle.center().x).abs() <= px(0.5));
        assert!((text.center().y - circle.center().y).abs() <= px(0.5));
    }
}

#[gpui_kit::test]
fn assistant_button_dots_match_hardware_layout(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (_view, cx) = init_window(cx, store);
    click_selector(cx, "tab-buttons");

    let mic = cx.debug_bounds("remote-key-Mic").expect("mic bounds");
    let blue = cx.debug_bounds("assistant-dot-blue").expect("blue dot");
    let red = cx.debug_bounds("assistant-dot-red").expect("red dot");
    let green = cx.debug_bounds("assistant-dot-green").expect("green dot");
    let yellow = cx.debug_bounds("assistant-dot-yellow").expect("yellow dot");

    assert!(blue.size.width >= px(9.));
    assert!(yellow.size.width >= red.size.width && red.size.width >= px(4.));
    assert!(red.size.width > green.size.width);

    assert!(blue.center().x < red.center().x && blue.center().y < red.center().y);
    assert!(green.center().x > red.center().x && green.center().y < red.center().y);
    assert!((yellow.center().x - red.center().x).abs() <= px(0.5));
    assert!(yellow.center().y > red.center().y);

    for dot in [blue, red, green, yellow] {
        assert!(dot.origin.x >= mic.origin.x);
        assert!(dot.origin.y >= mic.origin.y);
        assert!(dot.origin.x + dot.size.width <= mic.origin.x + mic.size.width);
        assert!(dot.origin.y + dot.size.height <= mic.origin.y + mic.size.height);
    }
}

#[gpui_kit::test]
fn remote_diagram_covers_every_physical_button(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (_view, cx) = init_window(cx, store);
    click_selector(cx, "tab-buttons");

    for button in [
        ButtonId::Up,
        ButtonId::Down,
        ButtonId::Left,
        ButtonId::Right,
        ButtonId::Ok,
        ButtonId::Back,
        ButtonId::Home,
        ButtonId::Tv,
        ButtonId::VolumeUp,
        ButtonId::VolumeDown,
        ButtonId::VolumeMute,
        ButtonId::Power,
        ButtonId::Mic,
        ButtonId::Youtube,
        ButtonId::Netflix,
    ] {
        let selector: &'static str = Box::leak(format!("remote-key-{button:?}").into_boxed_str());
        assert!(
            cx.debug_bounds(selector).is_some(),
            "physical key {button:?} missing diagram selector {selector}"
        );
    }
    for legacy in [ButtonId::Menu, ButtonId::InputSwitch, ButtonId::PlayPause] {
        let selector: &'static str = Box::leak(format!("remote-key-{legacy:?}").into_boxed_str());
        assert!(
            cx.debug_bounds(selector).is_none(),
            "{legacy:?} has no dedicated physical key on the remote"
        );
    }
}

#[gpui_kit::test]
fn settings_switches_persist_to_settings_yaml(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (view, cx) = init_window(cx, store.clone());
    click_selector(cx, "tab-settings");

    let initial = store.load_settings().unwrap();
    assert!(!initial.voice_capture.enabled);
    assert!(initial.tray.enabled);
    assert!(initial.tray.close_to_tray);
    assert!(!initial.autolaunch.enabled);

    scroll_to_selector(cx, &view, "voice-add-mic");
    click_selector(cx, "voice-add-mic");
    let settings = store.load_settings().unwrap();
    assert!(settings.voice_capture.enabled);
    assert!(settings.voice_slots[&ButtonId::Mic].enabled);

    scroll_to_selector(cx, &view, "voice-slot-enable-mic-control");
    click_selector(cx, "voice-slot-enable-mic-control");
    let settings = store.load_settings().unwrap();
    assert!(!settings.voice_capture.enabled);
    assert!(!settings.voice_slots[&ButtonId::Mic].enabled);

    view.update(cx, |app, _| {
        app.scroll.set_offset(gpui_kit::point(px(0.), px(0.)));
    });
    draw(cx);
    click_selector(cx, "switch-tray-control");
    assert!(!store.load_settings().unwrap().tray.enabled);

    click_selector(cx, "switch-close-to-tray-control");
    assert!(!store.load_settings().unwrap().tray.close_to_tray);

    click_selector(cx, "switch-autolaunch-control");
    assert!(store.load_settings().unwrap().autolaunch.enabled);
}

#[gpui_kit::test]
fn device_recent_recording_link_reveals_saved_wav(cx: &mut TestAppContext) {
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::rc::Rc;

    use sofadec_platform::VoiceCaptureEvent;

    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (view, cx) = init_window(cx, store);

    let opened: Rc<RefCell<Vec<PathBuf>>> = Rc::new(RefCell::new(Vec::new()));
    view.update(cx, |app, _| {
        let sink = opened.clone();
        app.set_recording_opener(Box::new(move |path| {
            sink.borrow_mut().push(path.to_path_buf());
        }));
    });

    click_selector(cx, "tab-device");
    draw(cx);
    assert!(
        cx.debug_bounds("last-recording-link").is_none(),
        "no recording link before any capture is saved"
    );

    let wav = dir.path().join("recordings/rec-20261214-210000.wav");
    view.update(cx, |app, cx| {
        app.on_engine_event(EngineEvent::VoiceCapture(VoiceCaptureEvent::Saved {
            path: wav.clone(),
            duration_ms: 2_340,
        }));
        cx.notify();
    });
    click_selector(cx, "last-recording-link");

    assert_eq!(opened.borrow().as_slice(), &[wav]);
}

#[test]
fn remote_diagram_icons_are_embedded_in_app_assets() {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::IconName as Lucide;

    for icon in [
        Lucide::ArrowLeft,
        Lucide::House,
        Lucide::Power,
        Lucide::VolumeX,
    ] {
        let path = icon.path();
        let loaded = sofadec_app::AppAssets
            .load(&path)
            .unwrap_or_else(|e| panic!("failed to load {path}: {e}"));
        assert!(loaded.is_some(), "icon not embedded in AppAssets: {path}");
    }
}

#[gpui_kit::test]
fn settings_export_then_import_bundle_reloads_bindings(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().join("cfg"));
    let mut bindings = sofadec_core::KeyBindingsDoc::default();
    bindings.bindings.set(
        ButtonId::Back,
        ButtonTrigger::SingleClick,
        Some(Action::Escape),
    );
    store.save_key_bindings(&bindings).unwrap();
    let exported = dir.path().join("exported.yaml");

    let (view, cx) = init_window(cx, store.clone());
    click_selector(cx, "tab-settings");
    scroll_to_selector(cx, &view, "export-bundle");
    click_selector(cx, "export-bundle");
    pump(cx);
    cx.simulate_new_path_selection(|_| Some(exported.clone()));
    pump(cx);
    assert!(exported.is_file());
    assert!(view.read_with(cx, |app, _| {
        app.import_export_status
            .as_deref()
            .unwrap_or("")
            .contains("已导出到")
    }));

    store
        .save_key_bindings(&sofadec_core::KeyBindingsDoc::default())
        .unwrap();
    cx.update(|window, cx| {
        view.update(cx, |app, cx| app.reload(window, cx));
    });
    assert_eq!(
        view.read_with(cx, |app, _| app
            .bindings
            .bindings
            .action_for(ButtonId::Back, ButtonTrigger::SingleClick)
            .cloned()),
        Some(Action::DeleteBackward)
    );

    click_selector(cx, "import-bundle");
    pump(cx);
    cx.simulate_path_prompt_response(|_| Some(vec![exported]));
    pump(cx);
    click_selector(cx, "dialog-ok");
    pump(cx);

    assert_eq!(
        view.read_with(cx, |app, _| app
            .bindings
            .bindings
            .action_for(ButtonId::Back, ButtonTrigger::SingleClick)
            .cloned()),
        Some(Action::Escape)
    );
    assert_eq!(sofadec_core::list_backups(store.root()).len(), 1);
}

#[gpui_kit::test]
fn profiles_export_delete_and_import_single_profile(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().join("cfg"));
    let mut profiles = sofadec_core::AppProfilesDoc::default();
    profiles.profiles.push(sofadec_core::AppProfile {
        id: "p-term".into(),
        name: "终端".into(),
        enabled: true,
        match_exe: vec!["gnome-terminal".into()],
        match_wm_class: vec![],
        overrides: Default::default(),
    });
    store.save_profiles(&profiles).unwrap();
    let exported = dir.path().join("term.yaml");

    let (view, cx) = init_window(cx, store);
    click_selector(cx, "tab-profiles");
    click_selector(cx, "export-profile-0");
    pump(cx);
    cx.simulate_new_path_selection(|_| Some(exported.clone()));
    pump(cx);
    assert!(exported.is_file());

    click_selector(cx, "delete-profile-0");
    assert_eq!(view.read_with(cx, |app, _| app.profiles.profiles.len()), 0);

    click_selector(cx, "import-profile");
    pump(cx);
    cx.simulate_path_prompt_response(|_| Some(vec![exported]));
    pump(cx);
    click_selector(cx, "dialog-ok");
    pump(cx);

    assert_eq!(
        view.read_with(cx, |app, _| app
            .profiles
            .profiles
            .iter()
            .map(|p| p.id.clone())
            .collect::<Vec<_>>()),
        vec!["p-term".to_string()]
    );
}

#[gpui_kit::test]
fn voice_slots_configure_persist_and_mode_cycle_toast(cx: &mut TestAppContext) {
    use sofadec_core::{VoiceMode, VoiceSlotSettings};

    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (view, cx) = init_window(cx, store.clone());
    click_selector(cx, "tab-settings");
    scroll_to_selector(cx, &view, "voice-add-mic");

    click_selector(cx, "voice-add-mic");
    assert!(cx.debug_bounds("voice-add-mic").is_none());
    click_selector(cx, "voice-slot-mode-mic-asr");
    click_selector(cx, "voice-slot-latch-mic-control");

    let settings = store.load_settings().unwrap();
    assert_eq!(
        settings.voice_slots[&ButtonId::Mic],
        VoiceSlotSettings {
            enabled: true,
            mode: VoiceMode::Asr,
            latch: false,
        }
    );

    scroll_to_selector(cx, &view, "voice-add-playpause");
    click_selector(cx, "voice-add-playpause");
    click_selector(cx, "voice-slot-mode-playpause-vmic");
    let settings = store.load_settings().unwrap();
    assert_eq!(settings.voice_slots.len(), 2);
    assert_eq!(
        settings.voice_slots[&ButtonId::PlayPause].mode,
        VoiceMode::Vmic
    );

    scroll_to_selector(cx, &view, "voice-slot-remove-playpause");
    click_selector(cx, "voice-slot-remove-playpause");
    assert!(store.load_settings().unwrap().voice_capture.enabled);

    let mut saved = store.load_settings().unwrap();
    saved.cycle_slot_mode(ButtonId::Mic);
    store.save_settings(&saved).unwrap();
    view.update(cx, |app, cx| {
        app.on_engine_event(EngineEvent::VoiceModeChanged {
            button: ButtonId::Mic,
            mode: VoiceMode::Vmic,
        });
        cx.notify();
    });
    draw(cx);
    assert_eq!(
        view.read_with(cx, |app, _| app.settings.voice_slots[&ButtonId::Mic].mode),
        VoiceMode::Vmic
    );
    assert!(view.read_with(cx, |app, _| app.pending_toast_for_test().is_none()));
    assert!(view.read_with(cx, |app, _| app.errors.is_empty()));
}
