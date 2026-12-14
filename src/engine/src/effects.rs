use sofadec_core::{Action, ButtonId, ButtonTrigger, GestureEffect};
use sofadec_platform::PlatformError;

use crate::engine::{Engine, EngineEvent};

impl Engine {
    pub(crate) fn release_all(&mut self) {
        self.release_long_holds();
        for effect in self.gesture.reset() {
            if let GestureEffect::HoldEnd(_, action) = effect {
                let _ = self.executor.hold_end(&action);
            }
        }
    }

    pub(crate) fn release_button(&mut self, button: ButtonId) {
        if let Some(action) = self.long_holds.remove(&button) {
            if let Err(e) = self.executor.hold_end(&action) {
                self.report_error(e.to_string());
            }
        }
    }

    fn release_long_holds(&mut self) {
        let held: Vec<Action> = self.long_holds.drain().map(|(_, a)| a).collect();
        for action in held {
            if let Err(e) = self.executor.hold_end(&action) {
                self.report_error(e.to_string());
            }
        }
    }

    pub(crate) fn apply_effects(&mut self, effects: Vec<GestureEffect>) {
        for effect in effects {
            let result = match effect {
                GestureEffect::Trigger(button, ButtonTrigger::LongPress) => {
                    match self.router.action_for(button, ButtonTrigger::LongPress) {
                        Some(action) if action.is_hold_only() => {
                            if self.long_holds.contains_key(&button) {
                                Ok(())
                            } else {
                                let res = self.run_action_value(button, &action, true);
                                if res.is_ok() {
                                    self.long_holds.insert(button, action);
                                }
                                res
                            }
                        }
                        action => self.run_action(button, action),
                    }
                }
                GestureEffect::Trigger(button, trigger) => {
                    let action = self.router.action_for(button, trigger);
                    self.run_action(button, action)
                }
                GestureEffect::HoldStart(button, action) => {
                    self.run_action_value(button, &action, true)
                }
                GestureEffect::HoldEnd(_, action) => self.executor.hold_end(&action),
            };
            if let Err(e) = result {
                self.report_error(e.to_string());
            }
        }
    }

    fn run_action(
        &mut self,
        button: ButtonId,
        action: Option<Action>,
    ) -> Result<(), PlatformError> {
        match action {
            Some(action) => self.run_action_value(button, &action, false),
            None => Ok(()),
        }
    }

    fn run_action_value(
        &mut self,
        button: ButtonId,
        action: &Action,
        hold: bool,
    ) -> Result<(), PlatformError> {
        if matches!(action, Action::VoiceModeCycle) {
            if !hold {
                self.cycle_voice_mode(button);
            }
            return Ok(());
        }
        let label = action.label();
        let res = if hold {
            self.executor.hold_start(action)
        } else {
            self.executor.execute_trigger(action)
        };
        if res.is_ok() {
            tracing::debug!("action executed: {label}");
            self.emit(EngineEvent::ActionExecuted { button, label });
        }
        res
    }
}
