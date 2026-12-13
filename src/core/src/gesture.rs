use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use crate::action::Action;
use crate::button::{ButtonId, ButtonTrigger};

pub const DOUBLE_CLICK_DELAY: Duration = Duration::from_millis(300);
pub const LONG_PRESS_DELAY: Duration = Duration::from_millis(550);
pub const MAX_HOLD_DURATION: Duration = Duration::from_secs(10);
pub const MOUSE_REPEAT_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandKind {
    ScheduleDouble,
    CancelDouble,
    ScheduleLong,
    CancelLong,
    Trigger(ButtonTrigger),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GestureCommand {
    pub kind: CommandKind,
    pub button: ButtonId,
}

impl GestureCommand {
    fn new(kind: CommandKind, button: ButtonId) -> Self {
        Self { kind, button }
    }
}

#[derive(Debug, Clone)]
struct ButtonState {
    is_pressed: bool,
    is_second_press: bool,
    waiting_for_second_press: bool,
    long_press_triggered: bool,
    recognizes_double_click: bool,
    recognizes_long_press: bool,
}

/// Pure per-button gesture state machine (ported from MoteDeck ButtonGestureRecognizer).
#[derive(Debug, Default)]
pub struct GestureRecognizer {
    states: HashMap<ButtonId, ButtonState>,
}

impl GestureRecognizer {
    pub fn is_tracking(&self, button: ButtonId) -> bool {
        self.states.contains_key(&button)
    }

    pub fn is_pressed(&self, button: ButtonId) -> bool {
        self.states
            .get(&button)
            .map(|s| s.is_pressed)
            .unwrap_or(false)
    }

    pub fn press(
        &mut self,
        button: ButtonId,
        recognizes_double_click: bool,
        recognizes_long_press: bool,
    ) -> Vec<GestureCommand> {
        if let Some(state) = self.states.get_mut(&button) {
            if !state.waiting_for_second_press {
                return Vec::new();
            }
            state.is_pressed = true;
            state.is_second_press = true;
            state.waiting_for_second_press = false;
            let mut cmds = vec![GestureCommand::new(CommandKind::CancelDouble, button)];
            if state.recognizes_long_press {
                cmds.push(GestureCommand::new(CommandKind::ScheduleLong, button));
            }
            return cmds;
        }

        self.states.insert(
            button,
            ButtonState {
                is_pressed: true,
                is_second_press: false,
                waiting_for_second_press: false,
                long_press_triggered: false,
                recognizes_double_click,
                recognizes_long_press,
            },
        );
        if recognizes_long_press {
            vec![GestureCommand::new(CommandKind::ScheduleLong, button)]
        } else {
            Vec::new()
        }
    }

    pub fn release(&mut self, button: ButtonId) -> Vec<GestureCommand> {
        let Some(state) = self.states.get_mut(&button) else {
            return Vec::new();
        };
        if !state.is_pressed {
            return Vec::new();
        }
        state.is_pressed = false;
        let mut cmds = Vec::new();
        if state.recognizes_long_press {
            cmds.push(GestureCommand::new(CommandKind::CancelLong, button));
        }
        if state.long_press_triggered {
            self.states.remove(&button);
            return cmds;
        }
        if state.is_second_press {
            self.states.remove(&button);
            cmds.push(GestureCommand::new(
                CommandKind::Trigger(ButtonTrigger::DoubleClick),
                button,
            ));
            return cmds;
        }
        if state.recognizes_double_click {
            state.waiting_for_second_press = true;
            cmds.push(GestureCommand::new(CommandKind::ScheduleDouble, button));
            return cmds;
        }
        self.states.remove(&button);
        cmds.push(GestureCommand::new(
            CommandKind::Trigger(ButtonTrigger::SingleClick),
            button,
        ));
        cmds
    }

    pub fn double_click_timed_out(&mut self, button: ButtonId) -> Vec<GestureCommand> {
        let Some(state) = self.states.get(&button) else {
            return Vec::new();
        };
        if !state.waiting_for_second_press || state.is_pressed {
            return Vec::new();
        }
        self.states.remove(&button);
        vec![GestureCommand::new(
            CommandKind::Trigger(ButtonTrigger::SingleClick),
            button,
        )]
    }

    pub fn long_press_timed_out(&mut self, button: ButtonId) -> Vec<GestureCommand> {
        let Some(state) = self.states.get_mut(&button) else {
            return Vec::new();
        };
        if !state.is_pressed || !state.recognizes_long_press {
            return Vec::new();
        }
        state.long_press_triggered = true;
        vec![GestureCommand::new(
            CommandKind::Trigger(ButtonTrigger::LongPress),
            button,
        )]
    }

    pub fn cancel(&mut self, button: ButtonId) {
        self.states.remove(&button);
    }

    pub fn reset(&mut self) {
        self.states.clear();
    }
}

pub trait BindingLookup {
    fn action_for(&self, button: ButtonId, trigger: ButtonTrigger) -> Option<Action>;
    fn recognizes_double(&self, button: ButtonId) -> bool {
        self.action_for(button, ButtonTrigger::DoubleClick)
            .is_some()
    }
    fn recognizes_long(&self, button: ButtonId) -> bool {
        self.action_for(button, ButtonTrigger::LongPress).is_some()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum GestureEffect {
    Trigger(ButtonId, ButtonTrigger),
    HoldStart(ButtonId, Action),
    HoldEnd(ButtonId, Action),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TimerKind {
    Double,
    Long,
    HoldGuard,
    Repeat,
}

#[derive(Debug, Clone, Copy)]
struct TimerEntry {
    deadline: Instant,
    seq: u64,
    generation: u64,
    button: ButtonId,
    kind: TimerKind,
}

/// Single-owner timer adapter. Lives entirely on the engine thread (or test harness),
/// so timer/release edges are serialized without cross-thread locks.
pub struct GestureEngine {
    recognizer: GestureRecognizer,
    timers: Vec<TimerEntry>,
    seq: u64,
    generation: u64,
    held_immediate: HashSet<ButtonId>,
    blocked_until_release: HashSet<ButtonId>,
    held_actions: HashMap<ButtonId, Action>,
}

impl Default for GestureEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl GestureEngine {
    pub fn new() -> Self {
        Self {
            recognizer: GestureRecognizer::default(),
            timers: Vec::new(),
            seq: 0,
            generation: 0,
            held_immediate: HashSet::new(),
            blocked_until_release: HashSet::new(),
            held_actions: HashMap::new(),
        }
    }

    pub fn has_active_gestures(&self) -> bool {
        !self.recognizer.states.is_empty() || !self.held_immediate.is_empty()
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.timers.iter().map(|t| t.deadline).min()
    }

    fn cancel_timer(&mut self, button: ButtonId, kind: TimerKind) {
        self.timers
            .retain(|t| !(t.button == button && t.kind == kind));
    }

    fn schedule(&mut self, button: ButtonId, kind: TimerKind, delay: Duration, now: Instant) {
        self.cancel_timer(button, kind);
        self.seq += 1;
        self.timers.push(TimerEntry {
            deadline: now + delay,
            seq: self.seq,
            generation: self.generation,
            button,
            kind,
        });
    }

    fn rollback_button(&mut self, button: ButtonId, effects: &mut Vec<GestureEffect>) {
        if let Some(action) = self.held_actions.remove(&button) {
            effects.push(GestureEffect::HoldEnd(button, action));
        }
        self.held_immediate.remove(&button);
        self.cancel_timer(button, TimerKind::Double);
        self.cancel_timer(button, TimerKind::Long);
        self.cancel_timer(button, TimerKind::HoldGuard);
        self.cancel_timer(button, TimerKind::Repeat);
        self.recognizer.cancel(button);
        self.blocked_until_release.insert(button);
    }

    pub fn press<L: BindingLookup>(
        &mut self,
        button: ButtonId,
        lookup: &L,
        now: Instant,
    ) -> Vec<GestureEffect> {
        let mut effects = Vec::new();
        if self.blocked_until_release.contains(&button) {
            return effects;
        }
        let recognizes_double = lookup.recognizes_double(button);
        let recognizes_long = lookup.recognizes_long(button);

        if !recognizes_double && !recognizes_long && !self.recognizer.is_tracking(button) {
            let Some(single) = lookup.action_for(button, ButtonTrigger::SingleClick) else {
                return effects;
            };
            self.held_immediate.insert(button);
            if single.is_key_hold() {
                self.held_actions.insert(button, single.clone());
                self.schedule(button, TimerKind::HoldGuard, MAX_HOLD_DURATION, now);
                effects.push(GestureEffect::HoldStart(button, single));
            } else if matches!(single, Action::MouseMove { .. }) {
                self.schedule(button, TimerKind::HoldGuard, MAX_HOLD_DURATION, now);
                self.schedule(button, TimerKind::Repeat, MOUSE_REPEAT_INTERVAL, now);
                effects.push(GestureEffect::Trigger(button, ButtonTrigger::SingleClick));
            } else {
                self.schedule(button, TimerKind::HoldGuard, MAX_HOLD_DURATION, now);
                effects.push(GestureEffect::Trigger(button, ButtonTrigger::SingleClick));
            }
            return effects;
        }

        let was_pressed = self.recognizer.is_pressed(button);
        let cmds = self
            .recognizer
            .press(button, recognizes_double, recognizes_long);
        if !was_pressed && self.recognizer.is_pressed(button) {
            self.schedule(button, TimerKind::HoldGuard, MAX_HOLD_DURATION, now);
        }
        self.execute_commands(cmds, now, &mut effects);
        effects
    }

    pub fn release(&mut self, button: ButtonId, now: Instant) -> Vec<GestureEffect> {
        let mut effects = Vec::new();
        self.cancel_timer(button, TimerKind::HoldGuard);
        self.cancel_timer(button, TimerKind::Repeat);
        if self.blocked_until_release.remove(&button) {
            return effects;
        }
        if let Some(action) = self.held_actions.remove(&button) {
            effects.push(GestureEffect::HoldEnd(button, action));
        }
        self.held_immediate.remove(&button);
        let cmds = self.recognizer.release(button);
        self.execute_commands(cmds, now, &mut effects);
        effects
    }

    pub fn poll(&mut self, now: Instant) -> Vec<GestureEffect> {
        let mut due = Vec::new();
        let mut i = 0;
        while i < self.timers.len() {
            if self.timers[i].deadline <= now {
                due.push(self.timers.swap_remove(i));
            } else {
                i += 1;
            }
        }
        due.sort_by_key(|t| (t.deadline, t.seq));
        let mut effects = Vec::new();
        for timer in due {
            if timer.generation != self.generation {
                continue;
            }
            match timer.kind {
                TimerKind::Double => {
                    let cmds = self.recognizer.double_click_timed_out(timer.button);
                    self.execute_commands(cmds, now, &mut effects);
                }
                TimerKind::Long => {
                    let cmds = self.recognizer.long_press_timed_out(timer.button);
                    self.execute_commands(cmds, now, &mut effects);
                }
                TimerKind::Repeat => {
                    if self.held_immediate.contains(&timer.button)
                        && !self.blocked_until_release.contains(&timer.button)
                    {
                        effects.push(GestureEffect::Trigger(
                            timer.button,
                            ButtonTrigger::SingleClick,
                        ));
                        self.schedule(timer.button, TimerKind::Repeat, MOUSE_REPEAT_INTERVAL, now);
                    }
                }
                TimerKind::HoldGuard => {
                    self.rollback_button(timer.button, &mut effects);
                }
            }
        }
        effects
    }

    pub fn reset(&mut self) -> Vec<GestureEffect> {
        self.generation += 1;
        self.timers.clear();
        let mut effects = Vec::new();
        for (button, action) in self.held_actions.drain() {
            effects.push(GestureEffect::HoldEnd(button, action));
        }
        self.held_immediate.clear();
        self.blocked_until_release.clear();
        self.recognizer.reset();
        effects
    }

    fn execute_commands(
        &mut self,
        cmds: Vec<GestureCommand>,
        now: Instant,
        effects: &mut Vec<GestureEffect>,
    ) {
        for cmd in cmds {
            match cmd.kind {
                CommandKind::ScheduleDouble => {
                    self.schedule(cmd.button, TimerKind::Double, DOUBLE_CLICK_DELAY, now)
                }
                CommandKind::CancelDouble => self.cancel_timer(cmd.button, TimerKind::Double),
                CommandKind::ScheduleLong => {
                    self.schedule(cmd.button, TimerKind::Long, LONG_PRESS_DELAY, now)
                }
                CommandKind::CancelLong => self.cancel_timer(cmd.button, TimerKind::Long),
                CommandKind::Trigger(trigger) => {
                    effects.push(GestureEffect::Trigger(cmd.button, trigger))
                }
            }
        }
    }
}
