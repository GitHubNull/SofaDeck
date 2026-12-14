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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VirtualMicSettings {
    pub enabled: bool,
    pub source_name: String,
}

impl Default for VirtualMicSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            source_name: "sofadec_mic".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AsrCorrection {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AsrSettings {
    pub language: String,
    pub use_itn: bool,
    pub num_threads: u32,
    pub model_dir: Option<PathBuf>,
    pub inject_text: bool,
    pub corrections: Vec<AsrCorrection>,
}

impl Default for AsrSettings {
    fn default() -> Self {
        Self {
            language: "zh".to_string(),
            use_itn: true,
            num_threads: 4,
            model_dir: None,
            inject_text: true,
            corrections: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    pub auto_check: bool,
    /// Unix timestamp in seconds of the last automatic check attempt.
    pub last_checked_at: Option<u64>,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            auto_check: true,
            last_checked_at: None,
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
    pub virtual_mic: VirtualMicSettings,
    pub asr: AsrSettings,
    pub update: UpdateSettings,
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
        for rule in &mut self.asr.corrections {
            rule.from = rule.from.trim().to_string();
            rule.to = rule.to.trim().to_string();
        }
        self.asr
            .corrections
            .retain(|rule| !rule.from.is_empty() && !rule.to.is_empty());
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
