use std::time::{Duration, Instant};

use crate::gesture::LONG_PRESS_DELAY;

pub const DEFAULT_TAP_MAX: Duration = LONG_PRESS_DELAY;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceGestureState {
    Idle,
    Holding,
    Latched,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceGestureDecision {
    Open,
    Latch,
    Close,
    Ignore,
}

#[derive(Debug, Clone)]
pub struct VoiceGestureLatch {
    state: VoiceGestureState,
    pressed_at: Option<Instant>,
    tap_max: Duration,
}

impl Default for VoiceGestureLatch {
    fn default() -> Self {
        Self::new(DEFAULT_TAP_MAX)
    }
}

impl VoiceGestureLatch {
    pub fn new(tap_max: Duration) -> Self {
        Self {
            state: VoiceGestureState::Idle,
            pressed_at: None,
            tap_max,
        }
    }

    pub fn state(&self) -> VoiceGestureState {
        self.state
    }

    pub fn is_latched(&self) -> bool {
        self.state == VoiceGestureState::Latched
    }

    pub fn is_active(&self) -> bool {
        self.state != VoiceGestureState::Idle
    }

    pub fn on_press(&mut self, now: Instant) -> VoiceGestureDecision {
        match self.state {
            VoiceGestureState::Holding => VoiceGestureDecision::Ignore,
            // Closing on the second press (not release) lets the tail-drain
            // window capture speech spoken right up to that press.
            VoiceGestureState::Latched => {
                self.reset();
                VoiceGestureDecision::Close
            }
            VoiceGestureState::Idle => {
                self.state = VoiceGestureState::Holding;
                self.pressed_at = Some(now);
                VoiceGestureDecision::Open
            }
        }
    }

    pub fn on_release(&mut self, now: Instant, latch_enabled: bool) -> VoiceGestureDecision {
        if self.state != VoiceGestureState::Holding {
            return VoiceGestureDecision::Ignore;
        }
        let held = self
            .pressed_at
            .take()
            .map(|at| now.saturating_duration_since(at))
            .unwrap_or_default();
        if latch_enabled && held < self.tap_max {
            self.state = VoiceGestureState::Latched;
            VoiceGestureDecision::Latch
        } else {
            self.state = VoiceGestureState::Idle;
            VoiceGestureDecision::Close
        }
    }

    pub fn reset(&mut self) -> bool {
        let was_active = self.is_active();
        self.state = VoiceGestureState::Idle;
        self.pressed_at = None;
        was_active
    }
}
