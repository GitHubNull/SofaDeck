use gpui_kit::{AppContext as _, Modifiers, TestAppContext, px, size};
use sofadec_app::app::{DeckApp, EditingScope};
use sofadec_app::load_remote_image;
use sofadec_app::pages::buttons::binding_key_id;
use sofadec_app::pages::buttons::layout::{
    BOARD_H, BoardGeometry, LEFT_BUTTONS, RIGHT_BUTTONS, Side, card_top, connector_route,
    hotspot_for,
};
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

fn cell_selector(button: ButtonId, trigger: ButtonTrigger) -> &'static str {
    Box::leak(format!("edit-binding-{}", binding_key_id(button, trigger)).into_boxed_str())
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

#[test]
fn remote_image_decodes_and_board_geometry_is_consistent() {
    let image = load_remote_image();
    let img_size = image.size(0);
    let img_w = u32::from(img_size.width) as f32;
    let img_h = u32::from(img_size.height) as f32;
    assert_eq!((img_w, img_h), (364.0, 1100.0));

    let board_w = 780.0;
    let geom = BoardGeometry::compute(board_w, img_w, img_h);
    assert!((geom.photo_x + geom.photo_w / 2.0 - board_w / 2.0).abs() < 0.01);
    assert!((geom.photo_y - (BOARD_H - geom.photo_h) / 2.0).abs() < 0.01);

    for (side, buttons) in [(Side::Left, LEFT_BUTTONS), (Side::Right, RIGHT_BUTTONS)] {
        for (ix, button) in buttons.iter().enumerate() {
            let start = geom.card_inner_midpoint(*button);
            let end = geom.hotspot_center(*button);
            assert!((start.y - (card_top(side, ix) + 25.0)).abs() < 0.01);
            let route = connector_route(start, end, side);
            assert_eq!((route.ctrl1.y, route.ctrl2.y), (start.y, end.y));
            match side {
                Side::Left => {
                    assert_eq!(start.x, geom.card_w);
                    assert!(route.ctrl1.x > start.x && route.ctrl2.x < end.x);
                }
                Side::Right => {
                    assert_eq!(start.x, board_w - geom.card_w);
                    assert!(route.ctrl1.x < start.x && route.ctrl2.x > end.x);
                }
            }
            let hs = hotspot_for(*button);
            assert!(hs.cx - hs.w / 2.0 >= 0.0 && hs.cx + hs.w / 2.0 <= 1.0);
            assert!(hs.cy - hs.h / 2.0 >= 0.0 && hs.cy + hs.h / 2.0 <= 1.0);
        }
    }
}

#[gpui_kit::test]
fn tab_navigation_hotspot_selection_and_physical_event_highlight(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (view, cx) = init_window(cx, store);
    assert_eq!(view.read_with(cx, |app, _| app.tab), 0);

    click_selector(cx, "tab-buttons");
    assert_eq!(view.read_with(cx, |app, _| app.tab), 1);

    let before = cx.debug_bounds("remote-key-VolumeUp").unwrap();
    click_selector(cx, "remote-key-VolumeUp");
    assert_eq!(
        view.read_with(cx, |app, _| app.selected_button),
        ButtonId::VolumeUp
    );
    assert_eq!(cx.debug_bounds("remote-key-VolumeUp").unwrap(), before);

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

    for (selector, tab) in [
        ("tab-profiles", 2),
        ("tab-settings", 3),
        ("tab-about", 4),
        ("tab-device", 0),
    ] {
        click_selector(cx, selector);
        assert_eq!(view.read_with(cx, |app, _| app.tab), tab);
    }
}

#[gpui_kit::test]
fn board_covers_all_physical_hotspots_and_extra_slot_cards(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (_view, cx) = init_window(cx, store);
    click_selector(cx, "tab-buttons");

    assert!(cx.debug_bounds("remote-board").is_some());
    for button in LEFT_BUTTONS.iter().chain(RIGHT_BUTTONS.iter()) {
        let hotspot: &'static str = Box::leak(format!("remote-key-{button:?}").into_boxed_str());
        let card: &'static str = Box::leak(format!("mapping-card-{button:?}").into_boxed_str());
        assert!(cx.debug_bounds(hotspot).is_some(), "missing {hotspot}");
        assert!(cx.debug_bounds(card).is_some(), "missing {card}");
    }
    for button in LEFT_BUTTONS
        .iter()
        .chain(RIGHT_BUTTONS.iter())
        .chain([ButtonId::Menu, ButtonId::InputSwitch, ButtonId::PlayPause].iter())
        .copied()
    {
        for trigger in ButtonTrigger::ALL {
            assert!(cx.debug_bounds(cell_selector(button, *trigger)).is_some());
        }
    }
    for legacy in [ButtonId::Menu, ButtonId::InputSwitch, ButtonId::PlayPause] {
        let hotspot: &'static str = Box::leak(format!("remote-key-{legacy:?}").into_boxed_str());
        assert!(cx.debug_bounds(hotspot).is_none());
    }
}

#[gpui_kit::test]
fn action_editor_opens_and_escape_closes_without_saving(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (_view, cx) = init_window(cx, store.clone());
    click_selector(cx, "tab-buttons");

    let selector = cell_selector(ButtonId::Youtube, ButtonTrigger::SingleClick);
    click_selector(cx, selector);
    assert!(cx.debug_bounds("dialog-0").is_some());

    cx.simulate_keystrokes("escape");
    cx.background_executor.run_until_parked();
    draw(cx);
    assert!(cx.debug_bounds("dialog-0").is_none());
    assert_eq!(
        store
            .load_key_bindings()
            .unwrap()
            .bindings
            .action_for(ButtonId::Youtube, ButtonTrigger::SingleClick),
        None
    );

    click_selector(cx, selector);
    click_selector(cx, "dialog-cancel");
    cx.background_executor.run_until_parked();
    draw(cx);
    assert!(cx.debug_bounds("dialog-0").is_none());
    assert_eq!(
        store
            .load_key_bindings()
            .unwrap()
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

    let selector = cell_selector(ButtonId::Mic, ButtonTrigger::SingleClick);
    click_selector(cx, selector);
    assert!(cx.debug_bounds("dialog-ok").is_some());
    assert!(cx.debug_bounds("dialog-cancel").is_some());

    click_selector(cx, "action-preset-select");
    cx.simulate_keystrokes("down down down down down down down down down enter");
    cx.background_executor.run_until_parked();
    draw(cx);

    click_selector(cx, "dialog-ok");
    cx.background_executor.run_until_parked();
    draw(cx);
    assert!(cx.debug_bounds("dialog-0").is_none());
    assert_eq!(
        store
            .load_key_bindings()
            .unwrap()
            .bindings
            .action_for(ButtonId::Mic, ButtonTrigger::SingleClick),
        Some(&Action::ContextMenu)
    );

    click_selector(cx, selector);
    click_selector(cx, "dialog-ok");
    cx.background_executor.run_until_parked();
    draw(cx);
    assert_eq!(
        store
            .load_key_bindings()
            .unwrap()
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

    let downs = std::iter::repeat_n("down", 23)
        .collect::<Vec<_>>()
        .join(" ");
    click_selector(cx, cell_selector(ButtonId::Mic, ButtonTrigger::LongPress));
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
            .action_for(ButtonId::Mic, ButtonTrigger::LongPress),
        Some(&Action::MouseLeftHold)
    );
    assert!(
        !saved
            .bindings
            .is_configured(ButtonId::Mic, ButtonTrigger::SingleClick)
    );

    click_selector(cx, cell_selector(ButtonId::Mic, ButtonTrigger::SingleClick));
    click_selector(cx, "action-preset-select");
    cx.simulate_keystrokes(&format!("{downs} enter"));
    cx.background_executor.run_until_parked();
    draw(cx);
    click_selector(cx, "dialog-ok");
    cx.background_executor.run_until_parked();
    draw(cx);

    assert_eq!(
        store
            .load_key_bindings()
            .unwrap()
            .bindings
            .action_for(ButtonId::Mic, ButtonTrigger::SingleClick),
        Some(&Action::CloseApplication {
            mode: sofadec_core::CloseMode::Current,
            target: None,
        })
    );
}

#[gpui_kit::test]
fn profile_override_restore_inherit_and_block_preserve_global(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (view, cx) = init_window(cx, store.clone());
    let global_combo = Action::KeyCombo {
        keys: vec![OutKey::LeftCtrl, OutKey::C],
    };
    let override_action = Action::LaunchApp {
        target: "htop".into(),
    };

    cx.update(|window, cx| {
        view.update(cx, |app, cx| {
            app.set_binding(
                ButtonId::Youtube,
                ButtonTrigger::SingleClick,
                Some(global_combo.clone()),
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
                Some(override_action.clone()),
                window,
                cx,
            );
            app.tab = 1;
            cx.notify();
        });
    });

    let mut router = sofadec_core::Router::new(
        view.read_with(cx, |app, _| app.bindings.clone()),
        store.load_profiles().unwrap(),
    );
    router.set_window(Some(WindowIdentity {
        process: "gnome-terminal".into(),
        wm_class: "Gnome-terminal".into(),
        wm_instance: "gnome-terminal".into(),
        title: "Shell".into(),
    }));
    assert_eq!(
        router.action_for(ButtonId::Youtube, ButtonTrigger::SingleClick),
        Some(override_action)
    );

    click_selector(
        cx,
        cell_selector(ButtonId::Youtube, ButtonTrigger::SingleClick),
    );
    assert!(cx.debug_bounds("dialog-restore-inherit").is_some());
    click_selector(cx, "dialog-ok");
    cx.background_executor.run_until_parked();
    draw(cx);
    assert_eq!(
        store.load_profiles().unwrap().profiles[0]
            .overrides
            .bindings
            .get(&ButtonId::Youtube),
        Some(&Action::LaunchApp {
            target: "htop".into()
        }),
        "saving an override without edits must keep its action even when the profile is not active in foreground"
    );

    click_selector(
        cx,
        cell_selector(ButtonId::Youtube, ButtonTrigger::SingleClick),
    );
    assert!(cx.debug_bounds("dialog-restore-inherit").is_some());
    click_selector(cx, "dialog-restore-inherit");
    cx.background_executor.run_until_parked();
    draw(cx);
    assert!(cx.debug_bounds("dialog-0").is_none());
    assert_eq!(
        store.load_profiles().unwrap().profiles[0]
            .overrides
            .bindings
            .get(&ButtonId::Youtube),
        None
    );

    click_selector(
        cx,
        cell_selector(ButtonId::Youtube, ButtonTrigger::SingleClick),
    );
    assert!(cx.debug_bounds("dialog-restore-inherit").is_none());
    click_selector(cx, "action-preset-select");
    let ups = std::iter::repeat_n("up", 27).collect::<Vec<_>>().join(" ");
    cx.simulate_keystrokes(&format!("{ups} enter"));
    cx.background_executor.run_until_parked();
    draw(cx);
    click_selector(cx, "dialog-ok");
    cx.background_executor.run_until_parked();
    draw(cx);

    assert_eq!(
        store.load_profiles().unwrap().profiles[0]
            .overrides
            .bindings
            .get(&ButtonId::Youtube),
        Some(&Action::Disabled)
    );
    assert_eq!(
        store
            .load_key_bindings()
            .unwrap()
            .bindings
            .action_for(ButtonId::Youtube, ButtonTrigger::SingleClick),
        Some(&global_combo)
    );
}

#[gpui_kit::test]
fn buttons_toolbar_add_and_remove_app_profile(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (view, cx) = init_window(cx, store.clone());
    view.update(cx, |app, cx| {
        app.last_external_window = Some(WindowIdentity {
            process: "nemo".into(),
            wm_class: "Nemo".into(),
            wm_instance: "nemo".into(),
            title: "Downloads".into(),
        });
        cx.notify();
    });
    click_selector(cx, "tab-buttons");
    assert!(cx.debug_bounds("buttons-reset-defaults").is_some());

    click_selector(cx, "buttons-add-app");
    assert!(cx.debug_bounds("dialog-ok").is_some());
    click_selector(cx, "dialog-ok");
    cx.background_executor.run_until_parked();
    draw(cx);

    assert!(matches!(
        view.read_with(cx, |app, _| app.scope),
        EditingScope::Profile(0)
    ));
    assert_eq!(store.load_profiles().unwrap().profiles[0].name, "nemo");
    assert!(cx.debug_bounds("buttons-remove-app").is_some());

    click_selector(cx, "buttons-remove-app");
    assert!(matches!(
        view.read_with(cx, |app, _| app.scope),
        EditingScope::Global
    ));
    assert!(store.load_profiles().unwrap().profiles.is_empty());
    assert!(cx.debug_bounds("buttons-reset-defaults").is_some());
}
