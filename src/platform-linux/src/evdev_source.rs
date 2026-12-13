use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use evdev::{Device, EventSummary};
use inotify::{Inotify, WatchMask};
use sofadec_platform::{DeviceIdentity, InputSource, KeyState, PlatformError, RawKeyEvent};

const REMOTE_VENDOR_ID: u16 = 0x18D1;
const REMOTE_PRODUCT_IDS: &[u16] = &[0x9450, 0x9451];

pub fn is_remote_device(device: &Device) -> bool {
    let id = device.input_id();
    if id.vendor() == REMOTE_VENDOR_ID && REMOTE_PRODUCT_IDS.contains(&id.product()) {
        return true;
    }
    matches!(
        device.name(),
        Some("Chromecast Remote" | "Google TV Remote")
    )
}

fn parse_hex_u16(value: &str) -> Option<u16> {
    u16::from_str_radix(value.trim(), 16).ok()
}

fn is_remote_vid_pid(vendor: u16, product: u16) -> bool {
    vendor == REMOTE_VENDOR_ID && REMOTE_PRODUCT_IDS.contains(&product)
}

fn is_remote_name(name: &str) -> bool {
    matches!(
        name.trim_matches('"'),
        "Chromecast Remote" | "Google TV Remote"
    )
}

#[doc(hidden)]
pub fn sysfs_remote_identity(sysfs_root: &Path, path: &Path) -> Option<DeviceIdentity> {
    let fname = path.file_name()?.to_str()?;
    let dev_dir = sysfs_root.join(fname).join("device");

    let vendor = std::fs::read_to_string(dev_dir.join("id/vendor"))
        .ok()
        .and_then(|s| parse_hex_u16(&s))
        .or_else(|| {
            std::fs::read_to_string(dev_dir.join("idVendor"))
                .ok()
                .and_then(|s| parse_hex_u16(&s))
        });
    let product = std::fs::read_to_string(dev_dir.join("id/product"))
        .ok()
        .and_then(|s| parse_hex_u16(&s))
        .or_else(|| {
            std::fs::read_to_string(dev_dir.join("idProduct"))
                .ok()
                .and_then(|s| parse_hex_u16(&s))
        });
    let name = std::fs::read_to_string(dev_dir.join("name")).ok();

    let matched = match (vendor, product) {
        (Some(v), Some(p)) => is_remote_vid_pid(v, p),
        _ => name.as_deref().is_some_and(is_remote_name),
    };
    if !matched {
        return None;
    }

    let (vendor_id, product_id) = match (vendor, product) {
        (Some(v), Some(p)) => (v, p),
        _ => (REMOTE_VENDOR_ID, REMOTE_PRODUCT_IDS[0]),
    };
    Some(DeviceIdentity {
        name: name
            .map(|s| s.trim_matches(['"', '\n', '\r']).to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Chromecast Remote".to_string()),
        vendor_id,
        product_id,
        version: 0,
        path: path.display().to_string(),
    })
}

/// Enumerates `/dev/input/event*` without relying on `evdev::enumerate()`, which
/// silently drops nodes the current user cannot open. When a remote node is
/// visible in sysfs but returns `EACCES`, report `PermissionDenied` explicitly.
pub fn find_remote_nodes() -> Result<Vec<(PathBuf, DeviceIdentity)>, PlatformError> {
    let mut found = Vec::new();
    let mut denied = Vec::new();
    let entries = match std::fs::read_dir("/dev/input") {
        Ok(entries) => entries,
        Err(_) => return Ok(found),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_event = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("event"));
        if !is_event {
            continue;
        }
        let sysfs_id = sysfs_remote_identity(Path::new("/sys/class/input"), &path);
        match Device::open(&path) {
            Ok(device) => {
                if is_remote_device(&device) {
                    let id = device.input_id();
                    found.push((
                        path.clone(),
                        DeviceIdentity {
                            name: device.name().unwrap_or("Chromecast Remote").to_string(),
                            vendor_id: id.vendor(),
                            product_id: id.product(),
                            version: id.version(),
                            path: path.display().to_string(),
                        },
                    ));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                if let Some(identity) = sysfs_id {
                    denied.push(format!("{} ({})", path.display(), identity.name));
                }
            }
            Err(_) => {}
        }
    }
    if !denied.is_empty() {
        return Err(PlatformError::PermissionDenied(format!(
            "发现遥控器节点 {} 但无权访问：请执行 sudo bash script/install.sh 安装 61-sofadeck.rules 并注销重新登录",
            denied.join(", ")
        )));
    }
    Ok(found)
}

pub struct EvdevSource {
    device: Device,
    identity: DeviceIdentity,
    /// Closing an evdev fd alone can leave the grab latched on some kernel/driver paths,
    /// so drop explicitly ungrabs.
    grabbed: bool,
}

impl EvdevSource {
    pub fn open(path: &Path, identity: DeviceIdentity) -> Result<Self, PlatformError> {
        let mut device = Device::open(path).map_err(|e| match e.kind() {
            io::ErrorKind::PermissionDenied => {
                PlatformError::PermissionDenied(format!("{} ({e})", path.display()))
            }
            io::ErrorKind::NotFound => PlatformError::DeviceGone(path.display().to_string()),
            _ => PlatformError::Other(e.to_string()),
        })?;
        device.grab().map_err(|e| match e.kind() {
            io::ErrorKind::PermissionDenied => {
                PlatformError::PermissionDenied(path.display().to_string())
            }
            _ => PlatformError::Other(format!("grab {}: {e}", path.display())),
        })?;
        Ok(Self {
            device,
            identity,
            grabbed: true,
        })
    }

    pub fn release_grab(&mut self) {
        if self.grabbed {
            let _ = self.device.ungrab();
            self.grabbed = false;
        }
    }
}

impl Drop for EvdevSource {
    fn drop(&mut self) {
        self.release_grab();
    }
}

impl InputSource for EvdevSource {
    fn device_info(&self) -> &DeviceIdentity {
        &self.identity
    }

    fn next_event(&mut self) -> Result<RawKeyEvent, PlatformError> {
        loop {
            let events = self.device.fetch_events().map_err(|e| {
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::BrokenPipe
                ) || matches!(e.raw_os_error(), Some(19))
                {
                    PlatformError::DeviceGone(self.identity.path.clone())
                } else {
                    PlatformError::Other(e.to_string())
                }
            })?;
            for event in events {
                if let EventSummary::Key(_, key, value) = event.destructure() {
                    let state = match value {
                        1 => KeyState::Pressed,
                        0 => KeyState::Released,
                        2 => KeyState::Repeat,
                        _ => continue,
                    };
                    return Ok(RawKeyEvent {
                        code: key.0,
                        state,
                        at: Instant::now(),
                    });
                }
            }
        }
    }
}

/// Watches /dev/input for node additions/removals so the engine can re-grab
/// the remote after BLE sleep/wake destroys and recreates its evdev nodes.
pub fn watch_input_nodes(
    stop: Arc<std::sync::atomic::AtomicBool>,
    mut on_change: impl FnMut() + Send,
) {
    let mut inotify = match Inotify::init() {
        Ok(i) => i,
        Err(_) => return,
    };
    if inotify
        .watches()
        .add(
            "/dev/input",
            WatchMask::CREATE
                | WatchMask::DELETE
                | WatchMask::ATTRIB
                | WatchMask::MOVE_SELF
                | WatchMask::MOVED_FROM
                | WatchMask::MOVED_TO,
        )
        .is_err()
    {
        return;
    }
    let mut buf = [0u8; 4096];
    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
        match inotify.read_events_blocking(&mut buf) {
            Ok(mut events) => {
                if events.next().is_some() {
                    on_change();
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
}
