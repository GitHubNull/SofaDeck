use gpui_kit::{AppContext as _, Modifiers, TestAppContext, px, size};
use sofadec_app::app::DeckApp;
use sofadec_core::ConfigStore;

fn draw(cx: &mut gpui_kit::VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
        window.draw(cx).clear(cx);
    });
}

#[gpui_kit::test]
fn client_decorated_titlebar_places_single_left_aligned_title(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
    });
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|cx| DeckApp::with_store(window, cx, Some(store), false));
        gpui_kit::component::Root::new(view, window, cx)
    });
    let mut cx = gpui_kit::VisualTestContext::from_window(handle.into(), cx);
    cx.simulate_resize(size(px(980.), px(680.)));
    draw(&mut cx);

    assert!(cx.debug_bounds("titlebar-app-title").is_none());

    cx.cx.simulate_window_decorations_change(
        handle.into(),
        gpui_kit::Decorations::Client {
            tiling: gpui_kit::Tiling::default(),
        },
    );
    draw(&mut cx);

    let title = cx
        .debug_bounds("titlebar-app-title")
        .expect("client-decorated window renders the custom titlebar title");
    let first_tab = cx.debug_bounds("tab-device").expect("device tab bounds");
    // 20px client shadow + 1px frame border + 12px titlebar padding = 33px.
    assert!(
        title.left() < px(48.),
        "title should be left-aligned: {title:?}"
    );
    assert!(
        title.bottom() <= first_tab.top(),
        "title belongs in the titlebar above the tabs"
    );

    let before = first_tab.left();
    let about = cx.debug_bounds("tab-about").expect("about tab bounds");
    cx.simulate_click(about.center(), Modifiers::default());
    draw(&mut cx);
    let about_after = cx
        .debug_bounds("tab-about")
        .expect("about tab still rendered");
    assert_eq!(about_after.left(), about.left());
    assert!(cx.debug_bounds("tab-device").unwrap().left() == before);
}

#[gpui_kit::test]
fn close_request_without_tray_quits_instead_of_minimizing(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
    });
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let mut deck_slot = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| DeckApp::with_store(window, cx, Some(store), false));
        deck_slot = Some(view.clone());
        gpui_kit::component::Root::new(view, window, cx)
    });
    let view = deck_slot.unwrap();
    draw(cx);

    let closed =
        cx.update(|window, cx| view.update(cx, |app, cx| app.handle_close_request(window, cx)));
    assert!(
        closed,
        "closing without a tray must quit instead of minimizing"
    );
}
