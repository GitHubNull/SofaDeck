use serde::{Deserialize, Serialize};
use sofadec_platform::WindowIdentity;

use crate::mapping::ButtonBindings;

pub const KEY_BINDINGS_SCHEMA_VERSION: u32 = 1;
pub const APP_PROFILES_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeyBindingsDoc {
    pub schema_version: u32,
    #[serde(flatten)]
    pub bindings: ButtonBindings,
}

impl Default for KeyBindingsDoc {
    fn default() -> Self {
        Self {
            schema_version: KEY_BINDINGS_SCHEMA_VERSION,
            bindings: ButtonBindings::default_bindings(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppProfile {
    pub id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub match_exe: Vec<String>,
    #[serde(default)]
    pub match_wm_class: Vec<String>,
    #[serde(default)]
    pub overrides: ButtonBindings,
}

fn default_true() -> bool {
    true
}

impl AppProfile {
    pub fn matches(&self, window: &WindowIdentity) -> bool {
        if !self.enabled {
            return false;
        }
        let exe = window.process.to_lowercase();
        let wm_class = window.wm_class.to_lowercase();
        let wm_instance = window.wm_instance.to_lowercase();
        self.match_exe.iter().any(|m| {
            let m = m.trim().to_lowercase();
            !m.is_empty() && m == exe
        }) || self.match_wm_class.iter().any(|m| {
            let m = m.trim().to_lowercase();
            !m.is_empty() && (m == wm_class || m == wm_instance)
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppProfilesDoc {
    pub schema_version: u32,
    #[serde(default)]
    pub profiles: Vec<AppProfile>,
}

impl Default for AppProfilesDoc {
    fn default() -> Self {
        Self {
            schema_version: APP_PROFILES_SCHEMA_VERSION,
            profiles: Vec::new(),
        }
    }
}
