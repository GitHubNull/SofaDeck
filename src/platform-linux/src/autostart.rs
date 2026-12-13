use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sofadec_core::atomic::{AtomicWriteError, atomic_write};
use sofadec_platform::{AutoLaunch, PlatformError};

/// XDG autostart implementation of [`AutoLaunch`] using a freedesktop `.desktop` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XdgAutoLaunch {
    dir: PathBuf,
    exec: PathBuf,
    args: Vec<String>,
}

impl XdgAutoLaunch {
    pub const DESKTOP_FILE_NAME: &'static str = "sofadec.desktop";

    pub fn new(dir: PathBuf, exec: PathBuf, args: Vec<String>) -> Self {
        Self { dir, exec, args }
    }

    /// Builds an autostart entry for the running executable with `--minimized`.
    ///
    /// The target directory is `$XDG_CONFIG_HOME/autostart`, falling back to
    /// `$HOME/.config/autostart` when `XDG_CONFIG_HOME` is unset or empty.
    pub fn for_current_exe() -> Result<Self, PlatformError> {
        let exec = std::env::current_exe().map_err(|e| {
            PlatformError::Other(format!("failed to resolve current executable path: {e}"))
        })?;
        let config_home = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .filter(|value| !value.is_empty())
                    .map(|home| PathBuf::from(home).join(".config"))
            })
            .ok_or_else(|| {
                PlatformError::Other(
                    "cannot resolve autostart directory: neither XDG_CONFIG_HOME nor HOME is set"
                        .to_owned(),
                )
            })?;

        Ok(Self::new(
            config_home.join("autostart"),
            exec,
            vec!["--minimized".to_owned()],
        ))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn exec(&self) -> &Path {
        &self.exec
    }

    pub fn args(&self) -> &[String] {
        &self.args
    }

    fn desktop_path(&self) -> PathBuf {
        self.dir.join(Self::DESKTOP_FILE_NAME)
    }

    fn render_entry(&self) -> String {
        let exec = self.exec.to_string_lossy();
        let mut exec_line = format!("Exec=\"{}\"", escape_double_quoted(&exec));
        for arg in &self.args {
            exec_line.push(' ');
            exec_line.push_str(&format_exec_arg(arg));
        }

        format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Version=1.0\n\
             Name=SofaDeck\n\
             Comment=Chromecast Voice Remote shortcut panel\n\
             {exec_line}\n\
             Terminal=false\n\
             NoDisplay=false\n\
             X-GNOME-Autostart-enabled=true\n"
        )
    }
}

impl AutoLaunch for XdgAutoLaunch {
    fn is_enabled(&self) -> bool {
        let expected = self.render_entry();
        match fs::read(self.desktop_path()) {
            Ok(actual) => actual == expected.as_bytes(),
            Err(_) => false,
        }
    }

    fn enable(&self) -> Result<(), PlatformError> {
        if self.is_enabled() {
            return Ok(());
        }
        fs::create_dir_all(&self.dir)
            .map_err(|e| map_io_error(&format!("create {}", self.dir.display()), e))?;
        let path = self.desktop_path();
        let content = self.render_entry();
        atomic_write(&path, content.as_bytes()).map_err(|e| map_atomic_error(&path, e))
    }

    fn disable(&self) -> Result<(), PlatformError> {
        let path = self.desktop_path();
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(map_io_error(&format!("remove {}", path.display()), e)),
        }
    }
}

fn escape_double_quoted(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        if ch == '"' || ch == '\\' {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}

/// Formats one argument according to the Desktop Entry `Exec` quoting rules.
fn format_exec_arg(arg: &str) -> String {
    const RESERVED: &[char] = &[
        ' ', '\t', '\n', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '#', '(', ')',
        '`',
    ];
    if arg.is_empty() || arg.contains(RESERVED) {
        format!("\"{}\"", escape_double_quoted(arg))
    } else {
        arg.to_owned()
    }
}

fn map_atomic_error(path: &Path, err: AtomicWriteError) -> PlatformError {
    match err {
        AtomicWriteError::Io(e) => map_io_error(&format!("write {}", path.display()), e),
    }
}

fn map_io_error(context: &str, err: io::Error) -> PlatformError {
    match err.kind() {
        io::ErrorKind::PermissionDenied => {
            PlatformError::PermissionDenied(format!("{context}: {err}"))
        }
        _ => PlatformError::Other(format!("{context}: {err}")),
    }
}
