use gpui_kit::component::ActiveTheme;
use gpui_kit::{AppContext as _, Modifiers, TestAppContext, px, size};
use sofadec_app::app::DeckApp;
use sofadec_app::pages::asr_corrections::{format_corrections, parse_corrections};
use sofadec_app::pages::asr_settings::AsrModelUiState;
use sofadec_core::{AsrCorrection, ButtonId, ConfigStore};
use sofadec_engine::EngineEvent;
use sofadec_platform_linux::asr::model::inspect_model;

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

fn open_settings_at(
    cx: &mut gpui_kit::VisualTestContext,
    view: &gpui_kit::Entity<DeckApp>,
    offset: f32,
) {
    click_selector(cx, "tab-settings");
    view.update(cx, |app, _| {
        app.scroll.set_offset(gpui_kit::point(px(0.), px(-offset)));
    });
    draw(cx);
}

fn assert_option_button_green(
    cx: &mut gpui_kit::VisualTestContext,
    selector: &'static str,
    selected: bool,
) {
    draw(cx);
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing option selector: {selector}"));
    let scale = cx.update(|window, _| window.scale_factor());
    let scaled = bounds.scale(scale);
    let bg = cx
        .update(|window, _| window.painted_quads())
        .into_iter()
        .filter(|q| {
            let b = q.bounds;
            (b.origin.x.as_f32() - scaled.origin.x.as_f32()).abs() < 1.5
                && (b.origin.y.as_f32() - scaled.origin.y.as_f32()).abs() < 1.5
                && (b.size.width.as_f32() - scaled.size.width.as_f32()).abs() < 1.5
                && (b.size.height.as_f32() - scaled.size.height.as_f32()).abs() < 1.5
        })
        .filter_map(|q| q.background.as_solid())
        .find(|c| c.a > 0.01);
    if selected {
        let expected = cx.update(|_, cx| cx.theme().success);
        let color = bg.unwrap_or_else(|| panic!("no filled quad for selected {selector}"));
        assert!(
            (color.h - expected.h).abs() < 1e-3
                && (color.s - expected.s).abs() < 1e-3
                && (color.l - expected.l).abs() < 1e-3,
            "{selector} selected bg {color:?} != success {expected:?}"
        );
    } else {
        assert!(
            bg.is_none(),
            "{selector} unselected should not be filled, got {bg:?}"
        );
    }
}

#[gpui_kit::test]
fn segmented_options_use_green_selected_state(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (view, cx) = init_window(cx, store);
    click_selector(cx, "tab-settings");
    view.update(cx, |app, _| {
        app.scroll.set_offset(gpui_kit::point(px(0.), px(-1050.)));
    });

    assert_option_button_green(cx, "asr-lang-zh", true);
    assert_option_button_green(cx, "asr-lang-en", false);
    click_selector(cx, "asr-lang-en");
    assert_option_button_green(cx, "asr-lang-zh", false);
    assert_option_button_green(cx, "asr-lang-en", true);

    view.update(cx, |app, _| {
        app.scroll.set_offset(gpui_kit::point(px(0.), px(-600.)));
    });
    click_selector(cx, "voice-add-mic");
    view.update(cx, |app, _| {
        app.scroll.set_offset(gpui_kit::point(px(0.), px(-650.)));
    });
    assert_option_button_green(cx, "voice-slot-mode-mic-record", true);
    assert_option_button_green(cx, "voice-slot-mode-mic-asr", false);
    click_selector(cx, "voice-slot-mode-mic-asr");
    assert_option_button_green(cx, "voice-slot-mode-mic-record", false);
    assert_option_button_green(cx, "voice-slot-mode-mic-asr", true);
}

#[gpui_kit::test]
fn virtual_mic_switch_persists_and_reverts_on_engine_failure(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (view, cx) = init_window(cx, store.clone());
    open_settings_at(cx, &view, 400.);

    assert!(cx.debug_bounds("switch-virtual-mic-control").is_some());
    click_selector(cx, "switch-virtual-mic-control");
    let settings = store.load_settings().unwrap();
    assert!(settings.virtual_mic.enabled);

    view.update(cx, |app, cx| {
        app.on_engine_event(EngineEvent::VirtualMicStatus(
            sofadec_platform_linux::vmic::VirtualMicStatus::Failed("mock pactl missing".into()),
        ));
        cx.notify();
    });
    draw(cx);
    assert!(!view.read_with(cx, |app, _| app.settings.virtual_mic.enabled));
    assert!(!store.load_settings().unwrap().virtual_mic.enabled);
}

#[gpui_kit::test]
fn asr_card_controls_persist_and_model_lifecycle_updates(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let model_dir = dir.path().join("models");
    let store = ConfigStore::new(dir.path().join("cfg"));
    let mut settings = store.load_settings().unwrap();
    settings.asr.model_dir = Some(model_dir.clone());
    store.save_settings(&settings).unwrap();

    let (view, cx) = init_window(cx, store.clone());
    open_settings_at(cx, &view, 2400.);

    assert!(matches!(
        view.read_with(cx, |app, _| app.asr_model_state.clone()),
        AsrModelUiState::Missing
    ));
    assert!(cx.debug_bounds("asr-model-remove").is_none());

    click_selector(cx, "asr-lang-en");
    click_selector(cx, "asr-threads-4");
    click_selector(cx, "switch-asr-itn-control");
    click_selector(cx, "switch-asr-inject-control");

    let saved = store.load_settings().unwrap();
    assert_eq!(saved.asr.language, "en");
    assert_eq!(saved.asr.num_threads, 4);
    assert!(!saved.asr.use_itn);
    assert!(!saved.asr.inject_text);

    let (model, tokens) = sofadec_platform_linux::asr::model::model_paths(Some(&model_dir));
    std::fs::create_dir_all(&model_dir).unwrap();
    std::fs::write(&tokens, b"tokens").unwrap();
    assert_eq!(
        AsrModelUiState::from_status(inspect_model(Some(&model_dir))),
        AsrModelUiState::Incomplete
    );
    view.update(cx, |app, cx| app.refresh_asr_model_state(cx));
    assert!(matches!(
        view.read_with(cx, |app, _| app.asr_model_state.clone()),
        AsrModelUiState::Incomplete
    ));

    std::fs::write(&model, vec![0u8; 128]).unwrap();
    view.update(cx, |app, cx| app.refresh_asr_model_state(cx));
    assert_eq!(
        view.read_with(cx, |app, _| app.asr_model_state.clone()),
        AsrModelUiState::Ready { size_bytes: 128 }
    );
    assert!(cx.debug_bounds("asr-model-remove").is_some());

    click_selector(cx, "asr-model-remove");
    assert!(!model.exists());
    assert!(!tokens.exists());
    assert!(matches!(
        view.read_with(cx, |app, _| app.asr_model_state.clone()),
        AsrModelUiState::Missing
    ));

    view.update(cx, |app, cx| {
        app.on_engine_event(EngineEvent::AsrText {
            button: Some(ButtonId::Mic),
            text: "你好世界".into(),
            injected: false,
        });
        cx.notify();
    });
    draw(cx);
    assert_eq!(
        view.read_with(cx, |app, _| app.last_asr_text.clone()),
        Some("你好世界".to_string())
    );
    assert!(cx.debug_bounds("asr-last-text").is_some());

    view.update(cx, |app, cx| {
        app.on_engine_event(EngineEvent::AsrText {
            button: Some(ButtonId::Mic),
            text: "injected".into(),
            injected: true,
        });
        cx.notify();
    });
    draw(cx);
    assert_eq!(
        view.read_with(cx, |app, _| app.last_asr_text.clone()),
        Some("injected".to_string())
    );
}

#[test]
fn correction_text_format_roundtrip_skips_comments_and_invalid_lines() {
    let parsed = parse_corrections(
        "# comment\n\n 复制没有问题 => 复测没有问题 \n invalid line \n => 缺左值\nfu4ce => 复测\nsofa deck => SofaDeck\n",
    );
    assert_eq!(
        parsed,
        vec![
            AsrCorrection {
                from: "复制没有问题".into(),
                to: "复测没有问题".into(),
            },
            AsrCorrection {
                from: "fu4ce".into(),
                to: "复测".into(),
            },
            AsrCorrection {
                from: "sofa deck".into(),
                to: "SofaDeck".into(),
            },
        ]
    );
    assert_eq!(parse_corrections(&format_corrections(&parsed)), parsed);
}

#[gpui_kit::test]
fn asr_corrections_dialog_adds_and_cancels_rules(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (view, cx) = init_window(cx, store.clone());
    open_settings_at(cx, &view, 2400.);

    click_selector(cx, "asr-corrections-open");
    assert!(cx.debug_bounds("asr-corrections-input").is_some());
    click_selector(cx, "asr-corrections-input");
    cx.simulate_input("复制没有问题 => 复测没有问题");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("sofa deck => SofaDeck");
    click_selector(cx, "dialog-ok");
    cx.background_executor.run_until_parked();
    draw(cx);

    assert!(cx.debug_bounds("dialog-ok").is_none());
    let saved = store.load_settings().unwrap();
    assert_eq!(
        saved.asr.corrections,
        vec![
            AsrCorrection {
                from: "复制没有问题".into(),
                to: "复测没有问题".into(),
            },
            AsrCorrection {
                from: "sofa deck".into(),
                to: "SofaDeck".into(),
            },
        ]
    );

    click_selector(cx, "asr-corrections-open");
    click_selector(cx, "asr-corrections-input");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("不应保存 => 取消");
    click_selector(cx, "dialog-cancel");
    cx.background_executor.run_until_parked();
    draw(cx);

    assert_eq!(
        store.load_settings().unwrap().asr.corrections,
        saved.asr.corrections
    );
}
