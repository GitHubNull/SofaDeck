use std::process::{Command, Stdio};
use std::time::Duration;

use sofadec_core::{Action, CloseMode, FocusMode};
use sofadec_platform::{
    DesktopControl, InputInjector, KeyState, MouseButton, OutKey, PlatformError,
};

pub const COMPOSITE_APP_DELAY: Duration = Duration::from_millis(1200);
pub const COMPOSITE_STEP_DELAY: Duration = Duration::from_millis(120);

pub fn composite_step_delay(step: &Action) -> Duration {
    if matches!(step, Action::LaunchApp { .. }) {
        COMPOSITE_APP_DELAY
    } else {
        COMPOSITE_STEP_DELAY
    }
}

pub type DesktopFactory = Box<dyn FnMut() -> Result<Box<dyn DesktopControl>, PlatformError>>;

pub struct ActionExecutor<I: InputInjector> {
    injector: I,
    desktop: Option<Box<dyn DesktopControl>>,
    desktop_factory: Option<DesktopFactory>,
}

impl<I: InputInjector> ActionExecutor<I> {
    pub fn new(injector: I) -> Self {
        Self {
            injector,
            desktop: None,
            desktop_factory: None,
        }
    }

    pub fn with_desktop_factory(
        injector: I,
        factory: impl FnMut() -> Result<Box<dyn DesktopControl>, PlatformError> + 'static,
    ) -> Self {
        let mut exec = Self::new(injector);
        exec.set_desktop_factory(factory);
        exec
    }

    pub fn set_desktop_factory(
        &mut self,
        factory: impl FnMut() -> Result<Box<dyn DesktopControl>, PlatformError> + 'static,
    ) {
        self.desktop = None;
        self.desktop_factory = Some(Box::new(factory));
    }

    pub fn injector(&mut self) -> &mut I {
        &mut self.injector
    }

    fn desktop_mut(&mut self) -> Result<&mut dyn DesktopControl, PlatformError> {
        if self.desktop.is_none() {
            let factory = self
                .desktop_factory
                .as_mut()
                .ok_or_else(|| PlatformError::DisplayUnavailable("桌面控制未初始化".into()))?;
            self.desktop = Some(factory()?);
        }
        Ok(self
            .desktop
            .as_mut()
            .expect("desktop just initialized")
            .as_mut())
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
            // Intercepted by the engine's voice session coordinator.
            Action::VoiceModeCycle => Ok(()),
            Action::MouseLeftClick => self.tap_mouse(MouseButton::Left),
            Action::MouseRightClick => self.tap_mouse(MouseButton::Right),
            Action::MouseMiddleClick => self.tap_mouse(MouseButton::Middle),
            Action::MouseX1Click => self.tap_mouse(MouseButton::Side),
            Action::MouseX2Click => self.tap_mouse(MouseButton::Extra),
            // Fallback when a hold-only action is bound outside the long-press slot.
            Action::MouseLeftHold => self.tap_mouse(MouseButton::Left),
            Action::MouseRightHold => self.tap_mouse(MouseButton::Right),
            Action::MouseX1Hold => self.tap_mouse(MouseButton::Side),
            Action::MouseX2Hold => self.tap_mouse(MouseButton::Extra),
            Action::MouseWheelUp => self.injector.scroll(0, 1),
            Action::MouseWheelDown => self.injector.scroll(0, -1),
            Action::MouseMove { dx, dy } => self.injector.mouse_move(*dx, *dy),
            Action::LaunchApp { target } => launch_app(target),
            Action::CloseApplication { mode, target } => match mode {
                CloseMode::Current => self.desktop_mut()?.close_active_window(),
                CloseMode::Specified => {
                    let name = target.as_deref().unwrap_or("").trim();
                    if name.is_empty() {
                        return Err(PlatformError::Other("empty close target".into()));
                    }
                    self.desktop_mut()?.close_windows_by_process(name)
                }
            },
            Action::FocusInput { mode, keys, x, y } => match mode {
                FocusMode::Shortcut => {
                    if keys.is_empty() {
                        return Err(PlatformError::Other("empty focus shortcut".into()));
                    }
                    self.injector.tap_combo(keys)
                }
                FocusMode::Point => {
                    self.desktop_mut()?.warp_pointer(*x, *y)?;
                    self.tap_mouse(MouseButton::Left)
                }
            },
            Action::Composite { steps } => {
                for (idx, step) in steps.iter().enumerate() {
                    self.execute_trigger(step)?;
                    if idx + 1 < steps.len() {
                        std::thread::sleep(composite_step_delay(step));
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
            Action::MouseLeftHold => self
                .injector
                .mouse_button(MouseButton::Left, KeyState::Pressed),
            Action::MouseRightHold => self
                .injector
                .mouse_button(MouseButton::Right, KeyState::Pressed),
            Action::MouseX1Hold => self
                .injector
                .mouse_button(MouseButton::Side, KeyState::Pressed),
            Action::MouseX2Hold => self
                .injector
                .mouse_button(MouseButton::Extra, KeyState::Pressed),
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
            Action::MouseLeftHold => self
                .injector
                .mouse_button(MouseButton::Left, KeyState::Released),
            Action::MouseRightHold => self
                .injector
                .mouse_button(MouseButton::Right, KeyState::Released),
            Action::MouseX1Hold => self
                .injector
                .mouse_button(MouseButton::Side, KeyState::Released),
            Action::MouseX2Hold => self
                .injector
                .mouse_button(MouseButton::Extra, KeyState::Released),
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
