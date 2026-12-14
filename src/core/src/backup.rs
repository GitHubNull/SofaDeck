use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::atomic::atomic_write;
use crate::config::ConfigError;

const MANAGED_FILES: [&str; 4] = [
    "key_bindings.yaml",
    "app_profiles.yaml",
    "keycodes.yaml",
    "settings.yaml",
];

/// Snapshot existing managed YAML files into `backups/<unix_ms>-<seq>/` before an import.
/// Returns `None` when no managed config file exists yet (fresh install).
pub fn backup_config_dir(root: &Path) -> Result<Option<PathBuf>, ConfigError> {
    let existing: Vec<&str> = MANAGED_FILES
        .iter()
        .copied()
        .filter(|name| root.join(name).is_file())
        .collect();
    if existing.is_empty() {
        return Ok(None);
    }

    let backups = root.join("backups");
    fs::create_dir_all(&backups)?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);

    for seq in 0..1000u32 {
        let dir = backups.join(format!("{stamp}-{seq:03}"));
        match fs::create_dir(&dir) {
            Ok(()) => {
                for name in &existing {
                    let bytes = fs::read(root.join(name))?;
                    atomic_write(&dir.join(name), &bytes)?;
                }
                return Ok(Some(dir));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }

    Err(ConfigError::Io(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "could not allocate a unique backup directory",
    )))
}

/// List backup snapshots, newest first.
pub fn list_backups(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(root.join("backups")) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    dirs.reverse();
    dirs
}
