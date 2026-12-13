use std::sync::{Mutex, PoisonError};

use ksni::blocking::TrayMethods;
use ksni::menu::{MenuItem, StandardItem};
use ksni::{Icon, OfflineReason, ToolTip, Tray};
use sofadec_platform::{PlatformError, TrayCommand, TrayIcon};

const DEFAULT_TOOLTIP: &str = "SofaDeck";
const SMALL_ICON_SIZE: usize = 22;
const LARGE_ICON_SIZE: usize = 32;

const SMALL_ICON_DATA: [u8; SMALL_ICON_SIZE * SMALL_ICON_SIZE * 4] =
    build_icon_data::<{ SMALL_ICON_SIZE * SMALL_ICON_SIZE * 4 }>(SMALL_ICON_SIZE);
const LARGE_ICON_DATA: [u8; LARGE_ICON_SIZE * LARGE_ICON_SIZE * 4] =
    build_icon_data::<{ LARGE_ICON_SIZE * LARGE_ICON_SIZE * 4 }>(LARGE_ICON_SIZE);

/// Builds a circular cyan-blue tray logo with a central key dot at compile time.
///
/// Each pixel is emitted as premultiplied ARGB32 in network byte order
/// (`[A, R, G, B]`), with fully transparent pixels outside the circle.
const fn build_icon_data<const LEN: usize>(size: usize) -> [u8; LEN] {
    assert!(LEN == size * size * 4);
    let mut data = [0u8; LEN];
    let center = size as f32 / 2.0;
    let outer_radius = center - 0.5;
    let ring_radius = center * 0.68;
    let dot_radius = center * 0.36;

    let outer_sq = outer_radius * outer_radius;
    let outer_fade_sq = (outer_radius - 1.0) * (outer_radius - 1.0);
    let ring_sq = ring_radius * ring_radius;
    let dot_sq = dot_radius * dot_radius;

    let mut y = 0;
    while y < size {
        let dy = (y as f32 + 0.5) - center;
        let mut x = 0;
        while x < size {
            let dx = (x as f32 + 0.5) - center;
            let dist_sq = dx * dx + dy * dy;
            if dist_sq <= outer_sq {
                let (r, g, b) = if dist_sq <= dot_sq {
                    (236, 254, 255) // bright central key dot
                } else if dist_sq <= ring_sq {
                    (8, 145, 178) // deep cyan-blue inner disc
                } else {
                    (34, 211, 238) // bright cyan outer ring
                };
                let alpha = if dist_sq > outer_fade_sq {
                    let coverage = (outer_sq - dist_sq) / (outer_sq - outer_fade_sq);
                    (coverage * 255.0 + 0.5) as u8
                } else {
                    255
                };
                let offset = (y * size + x) * 4;
                data[offset] = alpha;
                data[offset + 1] = premultiply(r, alpha);
                data[offset + 2] = premultiply(g, alpha);
                data[offset + 3] = premultiply(b, alpha);
            }
            x += 1;
        }
        y += 1;
    }
    data
}

const fn premultiply(channel: u8, alpha: u8) -> u8 {
    ((channel as u32 * alpha as u32 + 127) / 255) as u8
}

struct SofadecTray {
    tooltip: String,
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
        vec![
            Icon {
                width: SMALL_ICON_SIZE as i32,
                height: SMALL_ICON_SIZE as i32,
                data: SMALL_ICON_DATA.to_vec(),
            },
            Icon {
                width: LARGE_ICON_SIZE as i32,
                height: LARGE_ICON_SIZE as i32,
                data: LARGE_ICON_DATA.to_vec(),
            },
        ]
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
    let tray = SofadecTray {
        tooltip: DEFAULT_TOOLTIP.to_owned(),
        on_command: Box::new(on_command),
    };
    let handle = tray
        .spawn()
        .map_err(|e| PlatformError::DisplayUnavailable(e.to_string()))?;
    Ok(Box::new(KsniTrayHandle {
        handle: Mutex::new(Some(handle)),
    }))
}
