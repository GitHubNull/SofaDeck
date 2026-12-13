use std::process::{Command, Stdio};
use std::time::Duration;

use sofadec_core::Action;
use sofadec_platform::{InputInjector, KeyState, MouseButton, OutKey, PlatformError};

pub struct ActionExecutor<I: InputInjector> {
    injector: I,
}

impl<I: InputInjector> ActionExecutor<I> {
    pub fn new(injector: I) -> Self {
        Self { injector }
    }

    pub fn injector(&mut self) -> &mut I {
        &mut self.injector
    }

    pub fn execute_trigger(&mut self, action: &Action) -> Result<(), PlatformError> {
        match action {
            Action::Disabled => Ok(()),
            Action::KeyCombo { keys } => self.injector.tap_combo(keys),
            Action::Escape => self.tap_key(OutKey::Escape),
            Action::Return => self.tap_key(OutKey::Return),
            Action::ArrowUp => self.tap_key(OutKey::Up),
            Action::ArrowDown => self.tap_key(OutKey::Down),
            Action::ArrowLeft => self.tap_key(OutKey::Left),
            Action::ArrowRight => self.tap_key(OutKey::Right),
            Action::DeleteBackward => self.tap_key(OutKey::Backspace),
            Action::ShowDesktop => self.injector.tap_combo(&[OutKey::LeftSuper, OutKey::D]),
            Action::ContextMenu => self.tap_key(OutKey::Menu),
            Action::AppSwitcher => self.injector.tap_combo(&[OutKey::LeftAlt, OutKey::Tab]),
            Action::SystemVolumeUp => self.tap_key(OutKey::VolumeUp),
            Action::SystemVolumeDown => self.tap_key(OutKey::VolumeDown),
            Action::SystemVolumeMute => self.tap_key(OutKey::VolumeMute),
            Action::PlayPause => self.tap_key(OutKey::PlayPause),
            Action::MouseLeftClick => self.tap_mouse(MouseButton::Left),
            Action::MouseRightClick => self.tap_mouse(MouseButton::Right),
            Action::MouseMiddleClick => self.tap_mouse(MouseButton::Middle),
            Action::MouseWheelUp => self.injector.scroll(0, 1),
            Action::MouseWheelDown => self.injector.scroll(0, -1),
            Action::MouseMove { dx, dy } => self.injector.mouse_move(*dx, *dy),
            Action::LaunchApp { target } => launch_app(target),
            Action::Composite { steps } => {
                for (idx, step) in steps.iter().enumerate() {
                    self.execute_trigger(step)?;
                    if idx + 1 < steps.len() {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                }
                Ok(())
            }
        }
    }

    pub fn hold_start(&mut self, action: &Action) -> Result<(), PlatformError> {
        match action {
            Action::KeyCombo { keys } => {
                let mut ordered = keys.clone();
                ordered.sort_by_key(|k| k.modifier_rank().unwrap_or(10));
                for key in ordered {
                    self.injector.key(key, KeyState::Pressed)?;
                }
                Ok(())
            }
            Action::Escape => self.injector.key(OutKey::Escape, KeyState::Pressed),
            Action::Return => self.injector.key(OutKey::Return, KeyState::Pressed),
            Action::ArrowUp => self.injector.key(OutKey::Up, KeyState::Pressed),
            Action::ArrowDown => self.injector.key(OutKey::Down, KeyState::Pressed),
            Action::ArrowLeft => self.injector.key(OutKey::Left, KeyState::Pressed),
            Action::ArrowRight => self.injector.key(OutKey::Right, KeyState::Pressed),
            Action::DeleteBackward => self.injector.key(OutKey::Backspace, KeyState::Pressed),
            Action::ShowDesktop => self.injector.key(OutKey::LeftSuper, KeyState::Pressed),
            Action::ContextMenu => self.injector.key(OutKey::Menu, KeyState::Pressed),
            Action::AppSwitcher => self.injector.key(OutKey::LeftAlt, KeyState::Pressed),
            Action::SystemVolumeUp => self.injector.key(OutKey::VolumeUp, KeyState::Pressed),
            Action::SystemVolumeDown => self.injector.key(OutKey::VolumeDown, KeyState::Pressed),
            Action::SystemVolumeMute => self.injector.key(OutKey::VolumeMute, KeyState::Pressed),
            Action::PlayPause => self.injector.key(OutKey::PlayPause, KeyState::Pressed),
            other => self.execute_trigger(other),
        }
    }

    pub fn hold_end(&mut self, action: &Action) -> Result<(), PlatformError> {
        match action {
            Action::KeyCombo { keys } => {
                let mut ordered = keys.clone();
                ordered.sort_by_key(|k| std::cmp::Reverse(k.modifier_rank().unwrap_or(10)));
                for key in ordered {
                    self.injector.key(key, KeyState::Released)?;
                }
                Ok(())
            }
            Action::Escape => self.injector.key(OutKey::Escape, KeyState::Released),
            Action::Return => self.injector.key(OutKey::Return, KeyState::Released),
            Action::ArrowUp => self.injector.key(OutKey::Up, KeyState::Released),
            Action::ArrowDown => self.injector.key(OutKey::Down, KeyState::Released),
            Action::ArrowLeft => self.injector.key(OutKey::Left, KeyState::Released),
            Action::ArrowRight => self.injector.key(OutKey::Right, KeyState::Released),
            Action::DeleteBackward => self.injector.key(OutKey::Backspace, KeyState::Released),
            Action::ShowDesktop => {
                self.injector.key(OutKey::D, KeyState::Released)?;
                self.injector.key(OutKey::LeftSuper, KeyState::Released)
            }
            Action::ContextMenu => self.injector.key(OutKey::Menu, KeyState::Released),
            Action::AppSwitcher => {
                self.injector.key(OutKey::Tab, KeyState::Released)?;
                self.injector.key(OutKey::LeftAlt, KeyState::Released)
            }
            Action::SystemVolumeUp => self.injector.key(OutKey::VolumeUp, KeyState::Released),
            Action::SystemVolumeDown => self.injector.key(OutKey::VolumeDown, KeyState::Released),
            Action::SystemVolumeMute => self.injector.key(OutKey::VolumeMute, KeyState::Released),
            Action::PlayPause => self.injector.key(OutKey::PlayPause, KeyState::Released),
            _ => Ok(()),
        }
    }

    fn tap_key(&mut self, key: OutKey) -> Result<(), PlatformError> {
        self.injector.key(key, KeyState::Pressed)?;
        self.injector.key(key, KeyState::Released)
    }

    fn tap_mouse(&mut self, btn: MouseButton) -> Result<(), PlatformError> {
        self.injector.mouse_button(btn, KeyState::Pressed)?;
        self.injector.mouse_button(btn, KeyState::Released)
    }
}

fn launch_app(target: &str) -> Result<(), PlatformError> {
    let target = target.trim();
    if target.is_empty() {
        return Err(PlatformError::Other("empty launch target".into()));
    }
    let result = if target.contains(char::is_whitespace) {
        Command::new("sh")
            .arg("-c")
            .arg(target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    } else {
        Command::new(target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    };
    result
        .map(|_| ())
        .map_err(|e| PlatformError::Other(format!("launch {target}: {e}")))
}
