use gpui_kit::component::ActiveTheme;
use gpui_kit::{AppContext as _, BorderStyle, Modifiers, TestAppContext, px, size};
use sofadec_app::app::DeckApp;
use sofadec_core::{Action, ButtonId, ButtonTrigger, ConfigStore};
use sofadec_engine::EngineEvent;
use sofadec_platform::{DeviceIdentity, WindowIdentity};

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

fn assert_dashed_transparent_panel(cx: &mut gpui_kit::VisualTestContext, selector: &'static str) {
    draw(cx);
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing panel selector: {selector}"));
    let scale = cx.update(|window, _| window.scale_factor());
    let scaled = bounds.scale(scale);
    let quad = cx
        .update(|window, _| window.painted_quads())
        .into_iter()
        .find(|q| {
            (q.bounds.origin.x.as_f32() - scaled.origin.x.as_f32()).abs() < 1.5
                && (q.bounds.origin.y.as_f32() - scaled.origin.y.as_f32()).abs() < 1.5
                && (q.bounds.size.width.as_f32() - scaled.size.width.as_f32()).abs() < 1.5
                && (q.bounds.size.height.as_f32() - scaled.size.height.as_f32()).abs() < 1.5
        })
        .unwrap_or_else(|| panic!("no painted quad found for {selector}"));
    assert_eq!(
        quad.border_style,
        BorderStyle::Dashed,
        "{selector} should use a dashed border"
    );
    assert!(
        quad.background.is_transparent(),
        "{selector} should have a transparent background, not a gray fill"
    );
}

fn assert_switch_track_color(
    cx: &mut gpui_kit::VisualTestContext,
    selector: &'static str,
    expected: gpui_kit::Hsla,
) {
    draw(cx);
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing switch selector: {selector}"));
    let scale = cx.update(|window, _| window.scale_factor());
    let scaled = bounds.scale(scale);
    let track = cx
        .update(|window, _| window.painted_quads())
        .into_iter()
        .filter_map(|q| {
            let b = q.bounds;
            let w = b.size.width.as_f32();
            let h = b.size.height.as_f32();
            let inside = b.origin.x.as_f32() >= scaled.origin.x.as_f32() - 0.5
                && b.origin.y.as_f32() >= scaled.origin.y.as_f32() - 0.5
                && w <= scaled.size.width.as_f32() + 0.5
                && h <= scaled.size.height.as_f32() + 0.5;
            if !inside || (w - 36.0 * scale).abs() > 1.5 || (h - 20.0 * scale).abs() > 1.5 {
                return None;
            }
            q.background.as_solid()
        })
        .next()
        .unwrap_or_else(|| panic!("no switch track quad found for {selector}"));
    assert!(
        (track.h - expected.h).abs() < 1e-3
            && (track.s - expected.s).abs() < 1e-3
            && (track.l - expected.l).abs() < 1e-3
            && (track.a - expected.a).abs() < 1e-3,
        "{selector} track color {track:?} != expected {expected:?}"
    );
}

#[gpui_kit::test]
fn settings_and_device_panels_use_transparent_dashed_sections(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (view, cx) = init_window(cx, store);

    click_selector(cx, "tab-profiles");
    assert_dashed_transparent_panel(cx, "profiles-empty-state");

    view.update(cx, |app, _| {
        app.devices.push(DeviceIdentity {
            name: "Chromecast Remote".into(),
            vendor_id: 0x18d1,
            product_id: 0x9450,
            version: 0x0110,
            path: "/dev/input/event23".into(),
        });
    });
    click_selector(cx, "tab-device");
    assert_dashed_transparent_panel(cx, "device-connected-card");
    assert_dashed_transparent_panel(cx, "device-section-status");

    click_selector(cx, "tab-settings");
    assert_dashed_transparent_panel(cx, "settings-section-system");
    scroll_to_selector(cx, &view, "settings-section-recording");
    assert_dashed_transparent_panel(cx, "settings-section-recording");

    scroll_to_selector(cx, &view, "settings-section-voice");
    assert_dashed_transparent_panel(cx, "settings-section-voice");
    scroll_to_selector(cx, &view, "settings-section-asr");
    assert_dashed_transparent_panel(cx, "settings-section-asr");
    scroll_to_selector(cx, &view, "settings-section-backup");
    assert_dashed_transparent_panel(cx, "settings-section-backup");

    click_selector(cx, "tab-about");
    assert_dashed_transparent_panel(cx, "about-section-info");
    assert_dashed_transparent_panel(cx, "about-section-update");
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

    assert_dashed_transparent_panel(cx, "profiles-current-window-bar");
    click_selector(cx, "add-current-window");
    assert!(cx.debug_bounds("dialog-0").is_some());
    assert!(cx.debug_bounds("dialog-ok").is_some());

    click_selector(cx, "dialog-ok");
    cx.update(|_, _| {});
    cx.background_executor.run_until_parked();
    draw(cx);
    assert_dashed_transparent_panel(cx, "profile-card-0");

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
        app.active_profile = Some("google-chrome".into());
        let router = app.active_router();
        assert_eq!(
            router.active_profile().map(|p| p.name.as_str()),
            Some("google-chrome")
        );
    });
    assert_dashed_transparent_panel(cx, "profile-card-0");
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
    let success = cx.update(|_, cx| cx.theme().success);
    let off_gray = cx.update(|_, cx| *cx.theme().tokens.switch);
    assert_switch_track_color(cx, "switch-tray-control", success);
    assert_switch_track_color(cx, "switch-autolaunch-control", off_gray);

    click_selector(cx, "switch-tray-control");
    assert!(!store.load_settings().unwrap().tray.enabled);
    assert_switch_track_color(cx, "switch-tray-control", off_gray);

    click_selector(cx, "switch-close-to-tray-control");
    assert!(!store.load_settings().unwrap().tray.close_to_tray);

    click_selector(cx, "switch-autolaunch-control");
    assert!(store.load_settings().unwrap().autolaunch.enabled);
    assert_switch_track_color(cx, "switch-autolaunch-control", success);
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
    assert!(cx.debug_bounds("last-recording-link").is_none());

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
