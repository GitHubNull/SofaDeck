use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::Serialize;
use thiserror::Error;

use crate::atomic::{AtomicWriteError, atomic_write};
use crate::button::ButtonId;
use crate::profile::{AppProfilesDoc, KeyBindingsDoc};
use crate::settings::{SETTINGS_SCHEMA_VERSION, SettingsDoc};

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("cannot locate user config directory")]
    NoConfigDir,
    #[error("config io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("config parse error: {0}")]
    Parse(#[from] serde_yaml::Error),
    #[error(transparent)]
    Atomic(#[from] AtomicWriteError),
    #[error("unsupported schema version {0}")]
    UnsupportedVersion(u32),
}

#[derive(Debug, Clone)]
pub struct ConfigStore {
    root: PathBuf,
}

impl ConfigStore {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn user_default() -> Result<Self, ConfigError> {
        let dirs = ProjectDirs::from("io", "sofadec", "sofadec").ok_or(ConfigError::NoConfigDir)?;
        Ok(Self::new(dirs.config_dir().to_path_buf()))
    }

    pub fn root(&self) -> &PathBuf {
        &self.root
    }

    pub fn key_bindings_path(&self) -> PathBuf {
        self.root.join("key_bindings.yaml")
    }

    pub fn profiles_path(&self) -> PathBuf {
        self.root.join("app_profiles.yaml")
    }

    pub fn keycodes_path(&self) -> PathBuf {
        self.root.join("keycodes.yaml")
    }

    pub fn settings_path(&self) -> PathBuf {
        self.root.join("settings.yaml")
    }

    pub fn load_settings(&self) -> Result<SettingsDoc, ConfigError> {
        let path = self.settings_path();
        if !path.exists() {
            let doc = SettingsDoc::with_current_version();
            self.save_settings(&doc)?;
            return Ok(doc);
        }
        let raw = fs::read_to_string(&path)?;
        let mut doc: SettingsDoc = serde_yaml::from_str(&raw)?;
        if doc.schema_version > SETTINGS_SCHEMA_VERSION {
            return Err(ConfigError::UnsupportedVersion(doc.schema_version));
        }
        doc.schema_version = SETTINGS_SCHEMA_VERSION;
        doc.normalize();
        Ok(doc)
    }

    pub fn save_settings(&self, doc: &SettingsDoc) -> Result<(), ConfigError> {
        write_yaml_atomic(&self.settings_path(), doc)
    }

    pub fn load_keycode_overrides(&self) -> BTreeMap<u16, ButtonId> {
        let path = self.keycodes_path();
        let Ok(raw) = fs::read_to_string(path) else {
            return BTreeMap::new();
        };
        serde_yaml::from_str(&raw).unwrap_or_default()
    }

    pub fn save_keycode_overrides(&self, map: &BTreeMap<u16, ButtonId>) -> Result<(), ConfigError> {
        write_yaml_atomic(&self.keycodes_path(), map)
    }

    pub fn load_key_bindings(&self) -> Result<KeyBindingsDoc, ConfigError> {
        let path = self.key_bindings_path();
        if !path.exists() {
            let doc = KeyBindingsDoc::default();
            self.save_key_bindings(&doc)?;
            return Ok(doc);
        }
        let raw = fs::read_to_string(&path)?;
        let mut doc: KeyBindingsDoc = serde_yaml::from_str(&raw)?;
        if doc.schema_version > 1 {
            return Err(ConfigError::UnsupportedVersion(doc.schema_version));
        }
        doc.schema_version = 1;
        Ok(doc)
    }

    pub fn save_key_bindings(&self, doc: &KeyBindingsDoc) -> Result<(), ConfigError> {
        write_yaml_atomic(&self.key_bindings_path(), doc)
    }

    pub fn load_profiles(&self) -> Result<AppProfilesDoc, ConfigError> {
        let path = self.profiles_path();
        if !path.exists() {
            let doc = AppProfilesDoc::default();
            self.save_profiles(&doc)?;
            return Ok(doc);
        }
        let raw = fs::read_to_string(&path)?;
        let mut doc: AppProfilesDoc = serde_yaml::from_str(&raw)?;
        if doc.schema_version > 1 {
            return Err(ConfigError::UnsupportedVersion(doc.schema_version));
        }
        doc.schema_version = 1;
        Ok(doc)
    }

    pub fn save_profiles(&self, doc: &AppProfilesDoc) -> Result<(), ConfigError> {
        write_yaml_atomic(&self.profiles_path(), doc)
    }
}

pub(crate) fn write_yaml_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), ConfigError> {
    let mut text = serde_yaml::to_string(value)?;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    atomic_write(path, text.as_bytes())?;
    Ok(())
}
