use gpui_kit::{AppContext as _, Modifiers, TestAppContext, px, size};
use sofadec_app::app::DeckApp;
use sofadec_app::update::UpdateUiState;
use sofadec_core::ConfigStore;
use sofadec_engine::EngineEvent;
use sofadec_platform::DeviceIdentity;
use sofadec_platform_linux::update::{ReleaseAsset, ReleaseInfo, SemVersion};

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

fn scroll_to_selector(
    cx: &mut gpui_kit::VisualTestContext,
    view: &gpui_kit::Entity<DeckApp>,
    selector: &'static str,
) {
    for _ in 0..6 {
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

fn sample_release() -> ReleaseInfo {
    ReleaseInfo {
        tag: "v0.4.3".into(),
        version: SemVersion::parse("0.4.3").unwrap(),
        name: "SofaDeck v0.4.3".into(),
        notes: "## 本版变更\n- 电量显示".into(),
        url: "https://github.com/GitHubNull/SofaDeck/releases/tag/v0.4.3".into(),
        prerelease: false,
        package: Some(ReleaseAsset {
            name: "sofadec-0.4.3-linux-x86_64.tar.gz".into(),
            url: "https://github.com/GitHubNull/SofaDeck/releases/download/v0.4.3/sofadec-0.4.3-linux-x86_64.tar.gz".into(),
            size: 54_382_136,
        }),
        sums: Some(ReleaseAsset {
            name: "SHA256SUMS".into(),
            url: "https://github.com/GitHubNull/SofaDeck/releases/download/v0.4.3/SHA256SUMS".into(),
            size: 100,
        }),
    }
}

#[gpui_kit::test]
fn device_page_shows_battery_bar_and_resets_on_unavailable(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (view, cx) = init_window(cx, store);

    draw(cx);
    assert!(cx.debug_bounds("remote-battery-unavailable").is_some());
    assert!(cx.debug_bounds("header-battery").is_none());

    view.update(cx, |app, cx| {
        app.on_engine_event(EngineEvent::BatteryLevel(Some(85)));
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("remote-battery-bar").is_some());
    assert!(cx.debug_bounds("header-battery").is_some());
    assert_eq!(view.read_with(cx, |app, _| app.battery_level), Some(85));

    view.update(cx, |app, cx| {
        app.on_engine_event(EngineEvent::BatteryLevel(Some(12)));
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("remote-battery-bar").is_some());
    assert_eq!(view.read_with(cx, |app, _| app.battery_level), Some(12));

    view.update(cx, |app, cx| {
        app.devices.push(DeviceIdentity {
            name: "Chromecast Remote".into(),
            vendor_id: 0x18d1,
            product_id: 0x9450,
            version: 1,
            path: "/dev/input/event22".into(),
        });
        app.on_engine_event(EngineEvent::DeviceLost("/dev/input/event22".into()));
        cx.notify();
    });
    draw(cx);
    assert_eq!(view.read_with(cx, |app, _| app.battery_level), None);
    assert!(cx.debug_bounds("remote-battery-unavailable").is_some());
    assert!(cx.debug_bounds("header-battery").is_none());
}

#[gpui_kit::test]
fn about_page_auto_check_toggle_persists_and_states_render(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (view, cx) = init_window(cx, store.clone());

    click_selector(cx, "tab-about");
    assert!(view.read_with(cx, |app, _| app.settings.update.auto_check));

    scroll_to_selector(cx, &view, "switch-update-auto-check-control");
    click_selector(cx, "switch-update-auto-check-control");
    assert!(!store.load_settings().unwrap().update.auto_check);
    assert!(!view.read_with(cx, |app, _| app.settings.update.auto_check));

    click_selector(cx, "switch-update-auto-check-control");
    assert!(store.load_settings().unwrap().update.auto_check);

    let release = sample_release();
    view.update(cx, |app, cx| {
        app.set_update_state_for_test(UpdateUiState::Available(release.clone()));
        cx.notify();
    });
    scroll_to_selector(cx, &view, "update-available");
    assert!(cx.debug_bounds("update-available").is_some());
    assert!(cx.debug_bounds("update-download").is_some());
    assert!(cx.debug_bounds("update-open-page").is_some());

    view.update(cx, |app, cx| {
        app.set_update_state_for_test(UpdateUiState::Downloading {
            release: release.clone(),
            downloaded: 27_191_068,
            total: Some(54_382_136),
        });
        cx.notify();
    });
    scroll_to_selector(cx, &view, "update-downloading");
    assert!(cx.debug_bounds("update-downloading").is_some());
    click_selector(cx, "update-cancel-download");
    assert!(view.read_with(cx, |app, _| matches!(
        app.update_state,
        UpdateUiState::Downloading { .. }
    )));

    view.update(cx, |app, cx| {
        app.set_update_state_for_test(UpdateUiState::Downloaded {
            release: release.clone(),
            path: std::path::PathBuf::from("/tmp/sofadec-0.4.3-linux-x86_64.tar.gz"),
        });
        cx.notify();
    });
    scroll_to_selector(cx, &view, "update-downloaded");
    assert!(cx.debug_bounds("update-downloaded").is_some());
    assert!(cx.debug_bounds("update-open-downloaded").is_some());

    view.update(cx, |app, cx| {
        app.set_update_state_for_test(UpdateUiState::Failed("网络超时".into()));
        cx.notify();
    });
    scroll_to_selector(cx, &view, "update-failed");
    assert!(cx.debug_bounds("update-failed").is_some());
    assert!(cx.debug_bounds("update-check-now").is_some());

    view.update(cx, |app, cx| {
        app.set_update_state_for_test(UpdateUiState::UpToDate);
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("update-up-to-date").is_some());

    view.update(cx, |app, cx| {
        app.set_update_state_for_test(UpdateUiState::Checking);
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("update-checking").is_some());
    assert!(
        cx.debug_bounds("update-check-now").is_none(),
        "manual check hidden while busy"
    );
}
