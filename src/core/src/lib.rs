pub mod action;
pub mod atomic;
pub mod backup;
pub mod bundle;
pub mod button;
pub mod config;
pub mod gesture;
pub mod mapping;
pub mod profile;
pub mod router;
pub mod settings;
pub mod voice_gesture;

pub use action::{Action, ActionError, CloseMode, FocusMode, MAX_COMPOSITE_STEPS};
pub use backup::{backup_config_dir, list_backups};
pub use bundle::{BundleError, ConfigBundle, ImportOutcome, ProfileBundle};
pub use button::{ButtonId, ButtonTrigger};
pub use config::{ConfigError, ConfigStore};
pub use gesture::{BindingLookup, GestureEffect, GestureEngine, GestureRecognizer};
pub use mapping::{ButtonBindings, SecondaryBindings};
pub use profile::{AppProfile, AppProfilesDoc, KeyBindingsDoc};
pub use router::Router;
pub use settings::{
    AsrCorrection, AsrSettings, AutolaunchSettings, SETTINGS_SCHEMA_VERSION, SettingsDoc,
    TraySettings, UpdateSettings, VirtualMicSettings, VoiceCaptureSettings, VoiceMode,
    VoiceSlotSettings,
};
pub use voice_gesture::{
    DEFAULT_TAP_MAX, VoiceGestureDecision, VoiceGestureLatch, VoiceGestureState,
};

use button::ButtonTrigger as Trigger;

impl BindingLookup for ButtonBindings {
    fn action_for(&self, button: ButtonId, trigger: Trigger) -> Option<Action> {
        self.action_for(button, trigger).cloned()
    }
}

impl BindingLookup for Router {
    fn action_for(&self, button: ButtonId, trigger: Trigger) -> Option<Action> {
        Router::action_for(self, button, trigger)
    }
}
