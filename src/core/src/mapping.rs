use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::action::Action;
use crate::button::{ButtonId, ButtonTrigger};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SecondaryBindings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub double_click: Option<Action>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub long_press: Option<Action>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ButtonBindings {
    #[serde(default)]
    pub bindings: BTreeMap<ButtonId, Action>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub secondary_bindings: BTreeMap<ButtonId, SecondaryBindings>,
}

impl ButtonBindings {
    pub fn default_bindings() -> Self {
        let bindings = BTreeMap::from([
            (ButtonId::Power, Action::Escape),
            (ButtonId::Up, Action::ArrowUp),
            (ButtonId::Down, Action::ArrowDown),
            (ButtonId::Left, Action::ArrowLeft),
            (ButtonId::Right, Action::ArrowRight),
            (ButtonId::Ok, Action::Return),
            (ButtonId::Back, Action::DeleteBackward),
            (ButtonId::VolumeUp, Action::SystemVolumeUp),
            (ButtonId::VolumeDown, Action::SystemVolumeDown),
            (ButtonId::VolumeMute, Action::SystemVolumeMute),
            (ButtonId::Home, Action::ShowDesktop),
            (ButtonId::Menu, Action::ContextMenu),
            (ButtonId::Tv, Action::AppSwitcher),
            (ButtonId::PlayPause, Action::PlayPause),
        ]);
        Self {
            bindings,
            secondary_bindings: BTreeMap::new(),
        }
    }

    pub fn action_for(&self, button: ButtonId, trigger: ButtonTrigger) -> Option<&Action> {
        let action = match trigger {
            ButtonTrigger::SingleClick => self.bindings.get(&button),
            ButtonTrigger::DoubleClick => {
                self.secondary_bindings.get(&button)?.double_click.as_ref()
            }
            ButtonTrigger::LongPress => self.secondary_bindings.get(&button)?.long_press.as_ref(),
        }?;
        action.is_configured().then_some(action)
    }

    pub fn is_configured(&self, button: ButtonId, trigger: ButtonTrigger) -> bool {
        self.action_for(button, trigger).is_some()
    }

    pub fn has_secondary(&self, button: ButtonId) -> bool {
        self.is_configured(button, ButtonTrigger::DoubleClick)
            || self.is_configured(button, ButtonTrigger::LongPress)
    }

    /// Overlay uses tri-state per slot: `None` = inherit global, `Some(Action::Disabled)` = explicitly clear.
    pub fn set(&mut self, button: ButtonId, trigger: ButtonTrigger, action: Option<Action>) {
        match trigger {
            ButtonTrigger::SingleClick => match action {
                Some(action) => {
                    self.bindings.insert(button, action);
                }
                None => {
                    self.bindings.remove(&button);
                }
            },
            ButtonTrigger::DoubleClick => {
                let entry = self.secondary_bindings.entry(button).or_default();
                entry.double_click = action;
                if entry.double_click.is_none() && entry.long_press.is_none() {
                    self.secondary_bindings.remove(&button);
                }
            }
            ButtonTrigger::LongPress => {
                let entry = self.secondary_bindings.entry(button).or_default();
                entry.long_press = action;
                if entry.double_click.is_none() && entry.long_press.is_none() {
                    self.secondary_bindings.remove(&button);
                }
            }
        }
    }

    pub fn overlaid_with(&self, overlay: &ButtonBindings) -> ButtonBindings {
        let mut merged = self.clone();
        for (button, action) in &overlay.bindings {
            if action.is_configured() {
                merged.bindings.insert(*button, action.clone());
            } else {
                merged.bindings.remove(button);
            }
        }
        for (button, secondary) in &overlay.secondary_bindings {
            if let Some(action) = &secondary.double_click {
                if action.is_configured() {
                    merged.set(*button, ButtonTrigger::DoubleClick, Some(action.clone()));
                } else {
                    merged.set(*button, ButtonTrigger::DoubleClick, None);
                }
            }
            if let Some(action) = &secondary.long_press {
                if action.is_configured() {
                    merged.set(*button, ButtonTrigger::LongPress, Some(action.clone()));
                } else {
                    merged.set(*button, ButtonTrigger::LongPress, None);
                }
            }
        }
        merged
    }
}
