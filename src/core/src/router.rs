use sofadec_platform::WindowIdentity;

use crate::button::{ButtonId, ButtonTrigger};
use crate::mapping::ButtonBindings;
use crate::profile::{AppProfile, AppProfilesDoc, KeyBindingsDoc};

#[derive(Debug, Clone)]
pub struct Router {
    global: KeyBindingsDoc,
    profiles: AppProfilesDoc,
    current_window: Option<WindowIdentity>,
    active_profile_id: Option<String>,
}

impl Router {
    pub fn new(global: KeyBindingsDoc, profiles: AppProfilesDoc) -> Self {
        Self {
            global,
            profiles,
            current_window: None,
            active_profile_id: None,
        }
    }

    pub fn global(&self) -> &KeyBindingsDoc {
        &self.global
    }

    pub fn global_mut(&mut self) -> &mut KeyBindingsDoc {
        &mut self.global
    }

    pub fn profiles(&self) -> &AppProfilesDoc {
        &self.profiles
    }

    pub fn profiles_mut(&mut self) -> &mut AppProfilesDoc {
        &mut self.profiles
    }

    pub fn current_window(&self) -> Option<&WindowIdentity> {
        self.current_window.as_ref()
    }

    pub fn active_profile(&self) -> Option<&AppProfile> {
        let id = self.active_profile_id.as_ref()?;
        self.profiles.profiles.iter().find(|p| &p.id == id)
    }

    fn compute_active_id(&self) -> Option<String> {
        let window = self.current_window.as_ref()?;
        self.profiles
            .profiles
            .iter()
            .find(|p| p.matches(window))
            .map(|p| p.id.clone())
    }

    /// Returns true when the active profile changed.
    pub fn set_window(&mut self, window: Option<WindowIdentity>) -> bool {
        self.current_window = window;
        let next = self.compute_active_id();
        if next != self.active_profile_id {
            self.active_profile_id = next;
            true
        } else {
            false
        }
    }

    pub fn effective_bindings(&self) -> ButtonBindings {
        match self.active_profile() {
            Some(profile) => self.global.bindings.overlaid_with(&profile.overrides),
            None => self.global.bindings.clone(),
        }
    }

    pub fn action_for(&self, button: ButtonId, trigger: ButtonTrigger) -> Option<crate::Action> {
        let action = match trigger {
            ButtonTrigger::SingleClick => {
                let primary = self
                    .active_profile()
                    .and_then(|p| p.overrides.bindings.get(&button));
                match primary {
                    Some(action) => Some(action),
                    None => self.global.bindings.bindings.get(&button),
                }
            }
            ButtonTrigger::DoubleClick => {
                let secondary = self
                    .active_profile()
                    .and_then(|p| p.overrides.secondary_bindings.get(&button));
                match secondary.and_then(|s| s.double_click.as_ref()) {
                    Some(action) => Some(action),
                    None => self
                        .global
                        .bindings
                        .secondary_bindings
                        .get(&button)?
                        .double_click
                        .as_ref(),
                }
            }
            ButtonTrigger::LongPress => {
                let secondary = self
                    .active_profile()
                    .and_then(|p| p.overrides.secondary_bindings.get(&button));
                match secondary.and_then(|s| s.long_press.as_ref()) {
                    Some(action) => Some(action),
                    None => self
                        .global
                        .bindings
                        .secondary_bindings
                        .get(&button)?
                        .long_press
                        .as_ref(),
                }
            }
        }?;
        action.is_configured().then_some(action.clone())
    }

    pub fn has_any_binding(&self, button: ButtonId) -> bool {
        ButtonTrigger::ALL
            .iter()
            .any(|trigger| self.action_for(button, *trigger).is_some())
    }
}
