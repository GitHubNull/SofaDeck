use std::borrow::Cow;

use gpui_kit::assets::{Assets, icon_assets};
use gpui_kit::{
    AppContext as _, AssetSource, Bounds, Result, SharedString, TaskExt as _, WindowBounds,
    WindowOptions, application, px, size,
};
use sofadec_app::app::DeckApp;
use sofadec_core::ConfigStore;

icon_assets!(PreviewIcons, [ArrowLeft, House, Power, VolumeX]);

#[derive(Clone, Copy, Debug, Default)]
struct PreviewAssets;

impl AssetSource for PreviewAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(data) = PreviewIcons.load(path)? {
            return Ok(Some(data));
        }
        Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut out = PreviewIcons.list(path)?;
        out.extend(Assets.list(path)?);
        Ok(out)
    }
}

fn main() {
    let dir = std::env::temp_dir().join(format!("sofadec-preview-{}", std::process::id()));
    let store = ConfigStore::new(dir.clone());
    let args: Vec<String> = std::env::args().collect();
    let scroll = args
        .windows(2)
        .find(|w| w[0] == "--scroll")
        .and_then(|w| w[1].parse::<f32>().ok())
        .unwrap_or(0.0);
    let cleanup_dir = dir;
    application().with_assets(PreviewAssets).run(move |cx| {
        gpui_kit::init(cx);
        let bounds = Bounds::centered(None, size(px(980.), px(680.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(gpui_kit::TitlebarOptions {
                title: Some("SofaDeck Settings Preview".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |window, cx| {
            let view = cx.new(|cx| {
                let mut app = DeckApp::with_store(window, cx, Some(store), false);
                app.tab = 3;
                app
            });
            if scroll > 0.0 {
                let scroll_view = view.clone();
                cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(200))
                        .await;
                    scroll_view.update(cx, |app, cx| {
                        app.scroll.set_offset(gpui_kit::point(px(0.), px(-scroll)));
                        cx.notify();
                    });
                })
                .detach();
            }
            view
        })
        .detach_and_log_err(cx);
    });
    let _ = std::fs::remove_dir_all(cleanup_dir);
}
