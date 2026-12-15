pub mod app;
pub mod pages;
mod runtime;
mod ui;
pub mod update;
mod view;
mod voice_actions;

use std::borrow::Cow;
use std::sync::{Arc, OnceLock};

use gpui_kit::assets::Assets;
use gpui_kit::{
    AppContext as _, AssetSource, Bounds, RenderImage, Result, SharedString, Size, TaskExt as _,
    WindowBounds, WindowOptions, application, px, size,
};

use sofadec_platform_linux::single_instance::{InstanceGuard, acquire_default};

use crate::app::DeckApp;

#[derive(Clone, Copy, Debug, Default)]
pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Assets.list(path)
    }
}

pub fn load_window_icon() -> Option<Arc<image::RgbaImage>> {
    let png = include_bytes!("../../../doc/assets/icon.png");
    match image::load_from_memory_with_format(png, image::ImageFormat::Png) {
        Ok(img) => Some(Arc::new(img.into_rgba8())),
        Err(e) => {
            tracing::warn!("failed to decode embedded window icon: {e}");
            None
        }
    }
}

pub fn load_remote_image() -> Arc<RenderImage> {
    static REMOTE_IMAGE: OnceLock<Arc<RenderImage>> = OnceLock::new();
    REMOTE_IMAGE
        .get_or_init(|| {
            let png = include_bytes!("../../../doc/assets/remote-chromecast.png");
            let mut rgba = image::load_from_memory_with_format(png, image::ImageFormat::Png)
                .expect("embedded remote PNG decodes")
                .into_rgba8();
            // GPUI's RenderImage samples BGRA channel order.
            for px in rgba.pixels_mut() {
                px.0.swap(0, 2);
            }
            Arc::new(RenderImage::new(vec![image::Frame::new(rgba)]))
        })
        .clone()
}

pub fn run() {
    let start_minimized = std::env::args().any(|arg| arg == "--minimized");
    let primary = match acquire_default() {
        Ok(InstanceGuard::Primary(primary)) => primary,
        Ok(InstanceGuard::AlreadyRunning) => {
            tracing::info!("SofaDeck already running; asked existing window to show");
            return;
        }
        Err(e) => {
            eprintln!("无法确认单实例所有权，为避免重复独占遥控器已退出: {e}");
            std::process::exit(1);
        }
    };
    application().with_assets(AppAssets).run(move |cx| {
        gpui_kit::init(cx);
        let bounds: Bounds<gpui_kit::Pixels> = Bounds::centered(None, size(px(980.), px(680.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(gpui_kit::TitlebarOptions {
                title: Some("SofaDeck".into()),
                appears_transparent: true,
                ..Default::default()
            }),
            window_decorations: Some(gpui_kit::WindowDecorations::Client),
            app_owns_titlebar_drag: true,
            window_min_size: Some(Size {
                width: px(760.),
                height: px(520.),
            }),
            icon: load_window_icon(),
            app_id: Some("sofadec-app".into()),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |window, cx| {
            let view = cx.new(|cx| DeckApp::new_with_options(window, cx, start_minimized));
            view.update(cx, |this, cx| this.attach_single_instance(primary, cx));
            let weak = view.downgrade();
            window.on_window_should_close(cx, move |window, cx| {
                weak.update(cx, |this, cx| this.handle_close_request(window, cx))
                    .unwrap_or(true)
            });
            view
        })
        .detach_and_log_err(cx);
    });
}
