//! Open a recorded file in the desktop file manager with the file selected.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Build a percent-encoded RFC 8089 `file://` URI for a local path.
pub fn file_uri(path: &Path) -> String {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("/"))
            .join(path)
    };
    let mut out = String::from("file://");
    for byte in absolute.to_string_lossy().bytes() {
        match byte {
            b'/' | b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(byte));
            }
            _ => {
                out.push('%');
                out.push(char::from(b"0123456789ABCDEF"[(byte >> 4) as usize]));
                out.push(char::from(b"0123456789ABCDEF"[(byte & 0x0f) as usize]));
            }
        }
    }
    out
}

/// On Cinnamon, `nemo-desktop` owns `org.freedesktop.FileManager1` and its
/// `ShowItems` only spawns `nemo <file>` without selecting; the window process
/// `org.Nemo` implements the same interface with real selection.
pub fn file_manager_dest(desktop: &str) -> &'static str {
    if desktop
        .split(':')
        .any(|d| d.eq_ignore_ascii_case("cinnamon") || d.eq_ignore_ascii_case("x-cinnamon"))
    {
        "org.Nemo"
    } else {
        "org.freedesktop.FileManager1"
    }
}

fn session_file_manager_dest() -> &'static str {
    for key in [
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_DESKTOP",
        "DESKTOP_SESSION",
    ] {
        if let Ok(value) = std::env::var(key)
            && !value.is_empty()
        {
            return file_manager_dest(&value);
        }
    }
    "org.freedesktop.FileManager1"
}

/// `dbus-send` argument vector calling `org.freedesktop.FileManager1.ShowItems`
/// on `dest`, which opens the parent folder and selects `uri`.
pub fn show_items_args(dest: &str, uri: &str) -> [String; 6] {
    [
        "--session".into(),
        "--print-reply".into(),
        format!("--dest={dest}"),
        "/org/freedesktop/FileManager1".into(),
        "org.freedesktop.FileManager1.ShowItems".into(),
        format!("array:string:{uri}"),
    ]
}

/// Open the containing folder and select `path` without blocking the UI thread.
pub fn show_recording_in_folder(path: &Path) {
    let path = path.to_path_buf();
    std::thread::spawn(move || {
        if let Err(err) = show_in_file_manager(&path) {
            tracing::warn!("failed to reveal recording {}: {err}", path.display());
        }
    });
}

fn show_in_file_manager(path: &Path) -> std::io::Result<()> {
    let uri = file_uri(path);
    let dest = session_file_manager_dest();
    let output = Command::new("dbus-send")
        .args(show_items_args(dest, &uri))
        .arg("string:")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output();
    match &output {
        Ok(out) => {
            tracing::debug!(
                "FileManager1.ShowItems dest={dest} uri={uri} status={:?} stderr={}",
                out.status.code(),
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Err(err) => {
            tracing::warn!("dbus-send unavailable: {err}");
        }
    }
    let revealed = output.map(|o| o.status.success()).unwrap_or(false);
    if revealed {
        return Ok(());
    }
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    tracing::debug!(
        "ShowItems failed; falling back to xdg-open {}",
        dir.display()
    );
    Command::new("xdg-open")
        .arg(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(())
}
