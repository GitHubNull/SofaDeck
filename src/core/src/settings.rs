use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const SETTINGS_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TraySettings {
    pub enabled: bool,
    pub close_to_tray: bool,
}

impl Default for TraySettings {
    fn default() -> Self {
        Self {
            enabled: true,
            close_to_tray: true,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutolaunchSettings {
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceCaptureSettings {
    pub enabled: bool,
    pub output_dir: Option<PathBuf>,
    pub max_duration_secs: u32,
}

impl Default for VoiceCaptureSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            output_dir: None,
            max_duration_secs: 60,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SettingsDoc {
    pub schema_version: u32,
    pub tray: TraySettings,
    pub autolaunch: AutolaunchSettings,
    pub voice_capture: VoiceCaptureSettings,
}

impl SettingsDoc {
    pub fn with_current_version() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            ..Self::default()
        }
    }
}
