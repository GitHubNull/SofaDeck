use std::time::Duration;

use evdev::uinput::VirtualDevice;
use evdev::{AttributeSet, EventType, InputEvent, KeyCode, RelativeAxisCode};
use sofadec_platform::{InputInjector, KeyState, MouseButton, OutKey, PlatformError};

use crate::keycode_table::{MAX_X11_SAFE_EVDEV_CODE, out_key_code};

const EV_KEY: u16 = EventType::KEY.0;
const EV_REL: u16 = EventType::RELATIVE.0;
const EV_SYN: u16 = EventType::SYNCHRONIZATION.0;

pub struct UinputSink {
    device: VirtualDevice,
}

impl UinputSink {
    pub fn new() -> Result<Self, PlatformError> {
        let mut keys = AttributeSet::<KeyCode>::new();
        for key in OutKey::ALL {
            let code = out_key_code(*key);
            if code > MAX_X11_SAFE_EVDEV_CODE {
                return Err(PlatformError::Uinput(format!(
                    "{key:?} code {code} exceeds X11 limit"
                )));
            }
            keys.insert(KeyCode::new(code));
        }
        // Pointer buttons use BTN_* codes (>247) as button numbers in X, not X11 keycodes.
        for btn in [
            KeyCode::BTN_LEFT,
            KeyCode::BTN_RIGHT,
            KeyCode::BTN_MIDDLE,
            KeyCode::BTN_SIDE,
            KeyCode::BTN_EXTRA,
        ] {
            keys.insert(btn);
        }

        let mut rel = AttributeSet::<RelativeAxisCode>::new();
        for axis in [
            RelativeAxisCode::REL_X,
            RelativeAxisCode::REL_Y,
            RelativeAxisCode::REL_WHEEL,
            RelativeAxisCode::REL_HWHEEL,
        ] {
            rel.insert(axis);
        }

        let device = VirtualDevice::builder()
            .map_err(|e| map_uinput_err("open /dev/uinput", e))?
            .name("SofaDeck Virtual Input")
            .with_keys(&keys)
            .map_err(|e| map_uinput_err("with_keys", e))?
            .with_relative_axes(&rel)
            .map_err(|e| map_uinput_err("with_relative_axes", e))?
            .build()
            .map_err(|e| map_uinput_err("build", e))?;

        // Give the compositor / X server a moment to enumerate the new device.
        std::thread::sleep(Duration::from_millis(150));
        Ok(Self { device })
    }

    fn emit(&mut self, kind: u16, code: u16, value: i32) -> Result<(), PlatformError> {
        let events = [
            InputEvent::new(kind, code, value),
            InputEvent::new(EV_SYN, 0, 0),
        ];
        self.device
            .emit(&events)
            .map_err(|e| map_uinput_err("emit", e))
    }

    fn emit_batch(&mut self, batch: &[(u16, u16, i32)]) -> Result<(), PlatformError> {
        let mut events: Vec<InputEvent> = batch
            .iter()
            .map(|(k, c, v)| InputEvent::new(*k, *c, *v))
            .collect();
        events.push(InputEvent::new(EV_SYN, 0, 0));
        self.device
            .emit(&events)
            .map_err(|e| map_uinput_err("emit_batch", e))
    }
}

impl InputInjector for UinputSink {
    fn key(&mut self, key: OutKey, state: KeyState) -> Result<(), PlatformError> {
        let code = out_key_code(key);
        if code > MAX_X11_SAFE_EVDEV_CODE {
            return Err(PlatformError::Uinput(format!(
                "key code {code} exceeds X11 safe range"
            )));
        }
        let value = match state {
            KeyState::Pressed => 1,
            KeyState::Released => 0,
            KeyState::Repeat => 2,
        };
        self.emit(EV_KEY, code, value)
    }

    fn tap_combo(&mut self, keys: &[OutKey]) -> Result<(), PlatformError> {
        let mut batch = Vec::new();
        for key in keys {
            let code = out_key_code(*key);
            if code > MAX_X11_SAFE_EVDEV_CODE {
                return Err(PlatformError::Uinput(format!(
                    "key code {code} exceeds X11 safe range"
                )));
            }
            batch.push((EV_KEY, code, 1));
        }
        for key in keys.iter().rev() {
            batch.push((EV_KEY, out_key_code(*key), 0));
        }
        self.emit_batch(&batch)
    }

    fn mouse_move(&mut self, dx: i32, dy: i32) -> Result<(), PlatformError> {
        let mut batch = Vec::new();
        if dx != 0 {
            batch.push((EV_REL, RelativeAxisCode::REL_X.0, dx));
        }
        if dy != 0 {
            batch.push((EV_REL, RelativeAxisCode::REL_Y.0, dy));
        }
        if batch.is_empty() {
            return Ok(());
        }
        self.emit_batch(&batch)
    }

    fn mouse_button(&mut self, btn: MouseButton, state: KeyState) -> Result<(), PlatformError> {
        let code = match btn {
            MouseButton::Left => KeyCode::BTN_LEFT.0,
            MouseButton::Right => KeyCode::BTN_RIGHT.0,
            MouseButton::Middle => KeyCode::BTN_MIDDLE.0,
            MouseButton::Side => KeyCode::BTN_SIDE.0,
            MouseButton::Extra => KeyCode::BTN_EXTRA.0,
        };
        let value = match state {
            KeyState::Pressed => 1,
            KeyState::Released => 0,
            KeyState::Repeat => 2,
        };
        self.emit(EV_KEY, code, value)
    }

    fn scroll(&mut self, dx: i32, dy: i32) -> Result<(), PlatformError> {
        let mut batch = Vec::new();
        if dx != 0 {
            batch.push((EV_REL, RelativeAxisCode::REL_HWHEEL.0, dx));
        }
        if dy != 0 {
            batch.push((EV_REL, RelativeAxisCode::REL_WHEEL.0, dy));
        }
        if batch.is_empty() {
            return Ok(());
        }
        self.emit_batch(&batch)
    }
}

fn map_uinput_err(context: &str, e: std::io::Error) -> PlatformError {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => {
            PlatformError::PermissionDenied(format!("{context}: {e}"))
        }
        _ => PlatformError::Uinput(format!("{context}: {e}")),
    }
}
