use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::button::ButtonId;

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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoiceMode {
    #[default]
    Record,
    Asr,
    Vmic,
}

impl VoiceMode {
    pub const ALL: [VoiceMode; 3] = [VoiceMode::Record, VoiceMode::Asr, VoiceMode::Vmic];

    pub fn next(self) -> Self {
        match self {
            VoiceMode::Record => VoiceMode::Asr,
            VoiceMode::Asr => VoiceMode::Vmic,
            VoiceMode::Vmic => VoiceMode::Record,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            VoiceMode::Record => "本地录音",
            VoiceMode::Asr => "语音识别",
            VoiceMode::Vmic => "虚拟麦克风",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceSlotSettings {
    pub enabled: bool,
    pub mode: VoiceMode,
    pub latch: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SettingsDoc {
    pub schema_version: u32,
    pub tray: TraySettings,
    pub autolaunch: AutolaunchSettings,
    pub voice_capture: VoiceCaptureSettings,
    pub voice_slots: BTreeMap<ButtonId, VoiceSlotSettings>,
}

impl SettingsDoc {
    pub fn with_current_version() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            ..Self::default()
        }
    }

    /// Migrates legacy `voice_capture.enabled = true` into the Mic voice slot
    /// and keeps `voice_capture.enabled` mirroring whether any slot is active.
    /// Idempotent: an explicit `enabled: false` slot entry is never overwritten.
    pub fn normalize(&mut self) {
        if self.voice_slots.is_empty() && self.voice_capture.enabled {
            self.voice_slots.insert(
                ButtonId::Mic,
                VoiceSlotSettings {
                    enabled: true,
                    mode: VoiceMode::Record,
                    latch: false,
                },
            );
        }
        self.voice_capture.enabled = self.voice_slots.values().any(|slot| slot.enabled);
    }

    pub fn active_slot(&self, button: ButtonId) -> Option<VoiceSlotSettings> {
        self.voice_slots
            .get(&button)
            .copied()
            .filter(|slot| slot.enabled)
    }

    pub fn cycle_slot_mode(&mut self, button: ButtonId) -> Option<VoiceMode> {
        let slot = self.voice_slots.get_mut(&button)?;
        if !slot.enabled {
            return None;
        }
        slot.mode = slot.mode.next();
        Some(slot.mode)
    }
}
