use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::atomic::{AtomicWriteError, atomic_write};
use crate::backup::backup_config_dir;
use crate::button::ButtonId;
use crate::config::{ConfigError, ConfigStore, write_yaml_atomic};
use crate::profile::{
    APP_PROFILES_SCHEMA_VERSION, AppProfile, AppProfilesDoc, KEY_BINDINGS_SCHEMA_VERSION,
    KeyBindingsDoc,
};
use crate::settings::{SETTINGS_SCHEMA_VERSION, SettingsDoc};

pub const BUNDLE_VERSION: u32 = 1;
pub const BUNDLE_KIND: &str = "sofadec-config-bundle";
pub const PROFILE_BUNDLE_KIND: &str = "sofadec-profile";
pub const MAX_BUNDLE_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigBundle {
    pub kind: String,
    pub bundle_version: u32,
    pub key_bindings: KeyBindingsDoc,
    pub app_profiles: AppProfilesDoc,
    #[serde(default)]
    pub keycodes: BTreeMap<u16, ButtonId>,
    pub settings: SettingsDoc,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileBundle {
    pub kind: String,
    pub bundle_version: u32,
    pub profile: AppProfile,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportOutcome {
    pub backup_dir: Option<PathBuf>,
    pub imported_profile: Option<String>,
}

#[derive(Debug, Error)]
pub enum BundleError {
    #[error("读取或写入文件失败: {0}")]
    Io(#[from] std::io::Error),
    #[error("配置包格式无效: {0}")]
    Parse(#[from] serde_yaml::Error),
    #[error("文件类型不匹配（期望 {0}）")]
    WrongKind(&'static str),
    #[error("不支持的配置包版本: {0}")]
    UnsupportedVersion(u32),
    #[error("配置文档版本过新: {0}")]
    UnsupportedSchema(u32),
    #[error("配置包超过 4 MiB 大小上限")]
    TooLarge,
    #[error("布局 id 与名称不能为空")]
    EmptyProfileIdentity,
    #[error("找不到指定 id 的应用布局")]
    ProfileNotFound,
    #[error("不能导出到 SofaDeck 配置目录内，请选择其他位置")]
    InsideConfigDir,
    #[error(transparent)]
    Atomic(#[from] AtomicWriteError),
    #[error(transparent)]
    Config(#[from] ConfigError),
}

impl ConfigBundle {
    pub fn new(
        key_bindings: KeyBindingsDoc,
        app_profiles: AppProfilesDoc,
        keycodes: BTreeMap<u16, ButtonId>,
        settings: SettingsDoc,
    ) -> Self {
        Self {
            kind: BUNDLE_KIND.to_string(),
            bundle_version: BUNDLE_VERSION,
            key_bindings,
            app_profiles,
            keycodes,
            settings,
        }
    }

    pub fn from_yaml(text: &str) -> Result<Self, BundleError> {
        let value: serde_yaml::Value = serde_yaml::from_str(text)?;
        check_envelope_value(&value, BUNDLE_KIND)?;
        let mut bundle: Self = serde_yaml::from_value(value)?;
        if bundle.key_bindings.schema_version > KEY_BINDINGS_SCHEMA_VERSION {
            return Err(BundleError::UnsupportedSchema(
                bundle.key_bindings.schema_version,
            ));
        }
        if bundle.app_profiles.schema_version > APP_PROFILES_SCHEMA_VERSION {
            return Err(BundleError::UnsupportedSchema(
                bundle.app_profiles.schema_version,
            ));
        }
        if bundle.settings.schema_version > SETTINGS_SCHEMA_VERSION {
            return Err(BundleError::UnsupportedSchema(
                bundle.settings.schema_version,
            ));
        }
        bundle.key_bindings.schema_version = KEY_BINDINGS_SCHEMA_VERSION;
        bundle.app_profiles.schema_version = APP_PROFILES_SCHEMA_VERSION;
        bundle.settings.schema_version = SETTINGS_SCHEMA_VERSION;
        Ok(bundle)
    }
}

impl ProfileBundle {
    pub fn new(profile: AppProfile) -> Self {
        Self {
            kind: PROFILE_BUNDLE_KIND.to_string(),
            bundle_version: BUNDLE_VERSION,
            profile,
        }
    }

    pub fn from_yaml(text: &str) -> Result<Self, BundleError> {
        let value: serde_yaml::Value = serde_yaml::from_str(text)?;
        check_envelope_value(&value, PROFILE_BUNDLE_KIND)?;
        let bundle: Self = serde_yaml::from_value(value)?;
        if bundle.profile.id.trim().is_empty() || bundle.profile.name.trim().is_empty() {
            return Err(BundleError::EmptyProfileIdentity);
        }
        Ok(bundle)
    }
}

fn check_envelope_value(
    value: &serde_yaml::Value,
    expected: &'static str,
) -> Result<(), BundleError> {
    let Some(obj) = value.as_mapping() else {
        return Err(BundleError::WrongKind(expected));
    };
    let kind = obj
        .get("kind")
        .and_then(serde_yaml::Value::as_str)
        .unwrap_or("");
    if kind != expected {
        return Err(BundleError::WrongKind(expected));
    }
    let version = obj
        .get("bundle_version")
        .and_then(serde_yaml::Value::as_u64)
        .unwrap_or(0);
    if version == 0 || version > u64::from(BUNDLE_VERSION) {
        return Err(BundleError::UnsupportedVersion(
            u32::try_from(version).unwrap_or(u32::MAX),
        ));
    }
    Ok(())
}

fn read_bundle_file(path: &Path) -> Result<String, BundleError> {
    let meta = fs::metadata(path)?;
    if meta.len() > MAX_BUNDLE_BYTES {
        return Err(BundleError::TooLarge);
    }
    Ok(fs::read_to_string(path)?)
}

fn to_yaml_text<T: Serialize>(value: &T) -> Result<Vec<u8>, BundleError> {
    let mut text = serde_yaml::to_string(value)?;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    Ok(text.into_bytes())
}

impl ConfigStore {
    fn ensure_outside_root(&self, path: &Path) -> Result<(), BundleError> {
        let root = self
            .root()
            .canonicalize()
            .unwrap_or_else(|_| self.root().clone());
        let absolute = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()?.join(path)
        };
        let normalized = match (absolute.parent(), absolute.file_name()) {
            (Some(parent), Some(name)) => parent
                .canonicalize()
                .map(|p| p.join(name))
                .unwrap_or(absolute),
            _ => absolute,
        };
        if normalized.starts_with(&root) {
            return Err(BundleError::InsideConfigDir);
        }
        Ok(())
    }

    pub fn export_bundle(&self, path: &Path) -> Result<(), BundleError> {
        self.ensure_outside_root(path)?;
        let bundle = ConfigBundle::new(
            self.load_key_bindings()?,
            self.load_profiles()?,
            self.load_keycode_overrides(),
            self.load_settings()?,
        );
        atomic_write(path, &to_yaml_text(&bundle)?)?;
        Ok(())
    }

    pub fn export_profile(&self, id: &str, path: &Path) -> Result<(), BundleError> {
        self.ensure_outside_root(path)?;
        let profiles = self.load_profiles()?;
        let profile = profiles
            .profiles
            .into_iter()
            .find(|p| p.id == id)
            .ok_or(BundleError::ProfileNotFound)?;
        atomic_write(path, &to_yaml_text(&ProfileBundle::new(profile))?)?;
        Ok(())
    }

    /// Validate first, snapshot existing YAML files, then atomically replace all four docs.
    pub fn import_bundle(&self, path: &Path) -> Result<ImportOutcome, BundleError> {
        let bundle = ConfigBundle::from_yaml(&read_bundle_file(path)?)?;
        let backup_dir = backup_config_dir(self.root())?;
        write_yaml_atomic(&self.key_bindings_path(), &bundle.key_bindings)?;
        write_yaml_atomic(&self.profiles_path(), &bundle.app_profiles)?;
        write_yaml_atomic(&self.keycodes_path(), &bundle.keycodes)?;
        write_yaml_atomic(&self.settings_path(), &bundle.settings)?;
        Ok(ImportOutcome {
            backup_dir,
            imported_profile: None,
        })
    }

    /// Validate first, snapshot existing YAML files, then upsert the profile by `id`.
    pub fn import_profile(&self, path: &Path) -> Result<ImportOutcome, BundleError> {
        let bundle = ProfileBundle::from_yaml(&read_bundle_file(path)?)?;
        let backup_dir = backup_config_dir(self.root())?;
        let mut profiles = self.load_profiles()?;
        let id = bundle.profile.id.clone();
        if let Some(slot) = profiles.profiles.iter_mut().find(|p| p.id == id) {
            *slot = bundle.profile;
        } else {
            profiles.profiles.push(bundle.profile);
        }
        self.save_profiles(&profiles)?;
        Ok(ImportOutcome {
            backup_dir,
            imported_profile: Some(id),
        })
    }
}
