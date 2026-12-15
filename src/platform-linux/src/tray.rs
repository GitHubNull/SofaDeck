use std::sync::{Mutex, PoisonError};

use image::imageops::FilterType;
use ksni::blocking::TrayMethods;
use ksni::menu::{MenuItem, StandardItem};
use ksni::{Icon, OfflineReason, ToolTip, Tray};
use sofadec_platform::{PlatformError, TrayCommand, TrayIcon};

const DEFAULT_TOOLTIP: &str = "SofaDeck";
const SMALL_ICON_SIZE: u32 = 22;
const LARGE_ICON_SIZE: u32 = 32;
const APP_ICON_PNG: &[u8] = include_bytes!("../../../doc/assets/icon.png");

fn build_tray_pixmap(src: &image::Rgba32FImage, size: u32) -> Result<Icon, image::ImageError> {
    let resized = image::imageops::resize(src, size, size, FilterType::Lanczos3);
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    for px in resized.pixels() {
        let a = px.0[3].clamp(0.0, 1.0);
        let to_u8 = |v: f32| (v.clamp(0.0, a) * 255.0).round() as u8;
        // ksni expects premultiplied ARGB32 in network byte order ([A, R, G, B]).
        data.extend_from_slice(&[
            (a * 255.0).round() as u8,
            to_u8(px.0[0]),
            to_u8(px.0[1]),
            to_u8(px.0[2]),
        ]);
    }
    Ok(Icon {
        width: size as i32,
        height: size as i32,
        data,
    })
}

fn load_tray_icons() -> Result<Vec<Icon>, image::ImageError> {
    let rgba =
        image::load_from_memory_with_format(APP_ICON_PNG, image::ImageFormat::Png)?.into_rgba32f();
    // Premultiply in float before resampling so transparent black pixels do not
    // bleed dark fringes into the anti-aliased icon edges.
    let premul = image::Rgba32FImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let p = rgba.get_pixel(x, y).0;
        let a = p[3];
        image::Rgba([p[0] * a, p[1] * a, p[2] * a, a])
    });
    Ok(vec![
        build_tray_pixmap(&premul, SMALL_ICON_SIZE)?,
        build_tray_pixmap(&premul, LARGE_ICON_SIZE)?,
    ])
}

#[doc(hidden)]
pub fn debug_tray_icons() -> Result<Vec<Icon>, String> {
    load_tray_icons().map_err(|e| e.to_string())
}

struct SofadecTray {
    tooltip: String,
    icons: Vec<Icon>,
    on_command: Box<dyn Fn(TrayCommand) + Send + 'static>,
}

impl SofadecTray {
    fn emit(&self, command: TrayCommand) {
        (self.on_command)(command);
    }
}

impl Tray for SofadecTray {
    fn id(&self) -> String {
        "sofadec".to_owned()
    }

    fn title(&self) -> String {
        DEFAULT_TOOLTIP.to_owned()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.emit(TrayCommand::ShowWindow);
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        self.icons.clone()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: self.tooltip.clone(),
            ..Default::default()
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            StandardItem {
                label: "显示主窗口".to_owned(),
                icon_name: "window-restore".to_owned(),
                activate: Box::new(|this: &mut Self| this.emit(TrayCommand::ShowWindow)),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "退出".to_owned(),
                icon_name: "application-exit".to_owned(),
                activate: Box::new(|this: &mut Self| this.emit(TrayCommand::Quit)),
                ..Default::default()
            }
            .into(),
        ]
    }

    fn watcher_offline(&self, reason: OfflineReason) -> bool {
        tracing::warn!("system tray watcher offline: {reason:?}; waiting for watcher to return");
        true
    }
}

struct KsniTrayHandle {
    handle: Mutex<Option<ksni::blocking::Handle<SofadecTray>>>,
}

impl KsniTrayHandle {
    fn stop(&self) {
        let handle = self
            .handle
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(handle) = handle {
            handle.shutdown().wait();
        }
    }
}

impl TrayIcon for KsniTrayHandle {
    fn set_tooltip(&self, text: &str) {
        let guard = self.handle.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(handle) = guard.as_ref() {
            let _ = handle.update(|tray| {
                if tray.tooltip != text {
                    tray.tooltip = text.to_owned();
                }
            });
        }
    }

    fn shutdown(&self) {
        self.stop();
    }
}

impl Drop for KsniTrayHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Spawns a StatusNotifierItem system tray icon on a background thread.
///
/// Returns [`PlatformError::DisplayUnavailable`] if the session D-Bus or the
/// desktop's StatusNotifierWatcher is unavailable at startup.
pub fn spawn_tray_icon(
    on_command: impl Fn(TrayCommand) + Send + 'static,
) -> Result<Box<dyn TrayIcon>, PlatformError> {
    let icons = load_tray_icons().map_err(|e| PlatformError::DisplayUnavailable(e.to_string()))?;
    let tray = SofadecTray {
        tooltip: DEFAULT_TOOLTIP.to_owned(),
        icons,
        on_command: Box::new(on_command),
    };
    let handle = tray
        .spawn()
        .map_err(|e| PlatformError::DisplayUnavailable(e.to_string()))?;
    Ok(Box::new(KsniTrayHandle {
        handle: Mutex::new(Some(handle)),
    }))
}
