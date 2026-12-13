pub mod app;
pub mod pages;

use std::borrow::Cow;

use gpui_kit::assets::{Assets, icon_assets};
use gpui_kit::{
    AppContext as _, AssetSource, Bounds, Result, SharedString, Size, TaskExt as _, WindowBounds,
    WindowOptions, application, px, size,
};

use crate::app::DeckApp;

icon_assets!(RemoteIcons, [ArrowLeft, House, Power, VolumeX]);

#[derive(Clone, Copy, Debug, Default)]
pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(data) = RemoteIcons.load(path)? {
            return Ok(Some(data));
        }
        Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut out = RemoteIcons.list(path)?;
        out.extend(Assets.list(path)?);
        Ok(out)
    }
}

pub fn run() {
    application().with_assets(AppAssets).run(|cx| {
        gpui_kit::init(cx);
        let bounds: Bounds<gpui_kit::Pixels> = Bounds::centered(None, size(px(980.), px(680.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(gpui_kit::TitlebarOptions {
                title: Some("SofaDeck".into()),
                ..Default::default()
            }),
            window_min_size: Some(Size {
                width: px(760.),
                height: px(520.),
            }),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| DeckApp::new(window, cx))
        })
        .detach_and_log_err(cx);
    });
}
