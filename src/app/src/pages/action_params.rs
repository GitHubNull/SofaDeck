use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::{DialogAction, DialogButtonProps, DialogClose, DialogFooter};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::{ActiveTheme, IndexPath, WindowExt};
use gpui_kit::*;
use sofadec_core::{Action, ButtonId, ButtonTrigger, CloseMode, FocusMode};

use crate::app::{DeckApp, EditingScope};
use crate::pages::action_presets::{ParamKind, Preset, combo_text, parse_combo, visible_presets};

pub struct ActionEditor {
    trigger: ButtonTrigger,
    preset_select: Entity<SelectState<SearchableVec<String>>>,
    param_input: Entity<InputState>,
    dx_input: Entity<InputState>,
    dy_input: Entity<InputState>,
}

impl ActionEditor {
    pub fn new(
        initial: Option<Action>,
        trigger: ButtonTrigger,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let visible = visible_presets(trigger);
        let labels: Vec<String> = visible.iter().map(|p| p.label.to_string()).collect();
        let (mut selected, mut param, mut dx, mut dy) =
            (0usize, String::new(), "40".to_string(), "0".to_string());

        if let Some(action) = initial {
            let matched = visible.iter().position(|p| match (p.param, &action) {
                (ParamKind::LaunchTarget, Action::LaunchApp { target }) => {
                    param = target.clone();
                    true
                }
                (
                    ParamKind::CloseTarget,
                    Action::CloseApplication {
                        mode: CloseMode::Specified,
                        target,
                    },
                ) => {
                    param = target.clone().unwrap_or_default();
                    true
                }
                (
                    ParamKind::FocusShortcut,
                    Action::FocusInput {
                        mode: FocusMode::Shortcut,
                        keys,
                        ..
                    },
                ) => {
                    param = combo_text(keys);
                    true
                }
                (
                    ParamKind::FocusPoint,
                    Action::FocusInput {
                        mode: FocusMode::Point,
                        x,
                        y,
                        ..
                    },
                ) => {
                    dx = x.to_string();
                    dy = y.to_string();
                    true
                }
                (ParamKind::MouseMove, Action::MouseMove { dx: ddx, dy: ddy }) => {
                    dx = ddx.to_string();
                    dy = ddy.to_string();
                    true
                }
                (ParamKind::None, _)
                    if !action.is_hold_only() || trigger == ButtonTrigger::LongPress =>
                {
                    p.action == action
                }
                _ => false,
            });
            if let Some(ix) = matched {
                selected = ix;
            } else if let Action::KeyCombo { keys } = &action {
                selected = visible
                    .iter()
                    .position(|p| p.param == ParamKind::Combo)
                    .unwrap_or(0);
                param = combo_text(keys);
            }
        }

        let preset_select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(labels),
                Some(IndexPath::new(selected)),
                window,
                cx,
            )
        });
        let param_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("进程名 / 命令 / 组合键（如 Ctrl+Shift+S）")
                .default_value(param)
        });
        let dx_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("X / 水平值，如 40")
                .default_value(dx)
        });
        let dy_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Y / 垂直值，如 0")
                .default_value(dy)
        });

        cx.subscribe(
            &preset_select,
            |_, _, _: &SelectEvent<SearchableVec<String>>, cx| {
                cx.notify();
            },
        )
        .detach();

        Self {
            trigger,
            preset_select,
            param_input,
            dx_input,
            dy_input,
        }
    }

    fn visible(&self) -> Vec<&'static Preset> {
        visible_presets(self.trigger)
    }

    fn selected_preset(&self, cx: &App) -> &'static Preset {
        let label = self
            .preset_select
            .read(cx)
            .selected_value()
            .cloned()
            .unwrap_or_default();
        let visible = self.visible();
        visible
            .iter()
            .find(|p| p.label == label)
            .copied()
            .unwrap_or(visible[0])
    }

    fn coord(&self, input: &Entity<InputState>, cx: &App) -> i32 {
        input
            .read(cx)
            .value()
            .trim()
            .parse::<i32>()
            .unwrap_or(0)
            .clamp(0, i16::MAX as i32)
    }

    pub fn build_action(&self, cx: &App) -> Option<Action> {
        let preset = self.selected_preset(cx);
        let text = || self.param_input.read(cx).value().trim().to_string();
        match preset.param {
            ParamKind::None if matches!(preset.action, Action::Disabled) => None,
            ParamKind::None => Some(preset.action.clone()),
            ParamKind::Combo => parse_combo(&text()).or_else(|| Some(preset.action.clone())),
            ParamKind::LaunchTarget => {
                let target = text();
                (!target.is_empty()).then_some(Action::LaunchApp { target })
            }
            ParamKind::CloseTarget => {
                let target = text();
                (!target.is_empty()).then_some(Action::CloseApplication {
                    mode: CloseMode::Specified,
                    target: Some(target),
                })
            }
            ParamKind::FocusShortcut => match parse_combo(&text()) {
                Some(Action::KeyCombo { keys }) => Some(Action::FocusInput {
                    mode: FocusMode::Shortcut,
                    keys,
                    x: 0,
                    y: 0,
                }),
                _ => None,
            },
            ParamKind::FocusPoint => Some(Action::FocusInput {
                mode: FocusMode::Point,
                keys: vec![],
                x: self.coord(&self.dx_input, cx),
                y: self.coord(&self.dy_input, cx),
            }),
            ParamKind::MouseMove => {
                let dx = self
                    .dx_input
                    .read(cx)
                    .value()
                    .trim()
                    .parse::<i32>()
                    .unwrap_or(40);
                let dy = self
                    .dy_input
                    .read(cx)
                    .value()
                    .trim()
                    .parse::<i32>()
                    .unwrap_or(0);
                Some(Action::MouseMove { dx, dy })
            }
        }
    }
}

impl Render for ActionEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let preset = self.selected_preset(cx);
        let param_label = match preset.param {
            ParamKind::Combo => {
                "组合键（格式: Ctrl+Shift+字母，支持 A-Z / F1-F24 / 方向键 / 空格等）"
            }
            ParamKind::LaunchTarget => "启动命令或桌面应用名（例如 google-chrome、nemo、spotify）",
            ParamKind::CloseTarget => {
                "进程名（例如 gedit、nemo、google-chrome；仅发送 WM_CLOSE，不强杀）"
            }
            ParamKind::FocusShortcut => "聚焦快捷键（例如 Ctrl+L、Alt+S；按下即发送）",
            ParamKind::FocusPoint | ParamKind::MouseMove | ParamKind::None => "",
        };
        let (x_label, y_label) = match preset.param {
            ParamKind::FocusPoint => ("屏幕 X 坐标 (px)", "屏幕 Y 坐标 (px)"),
            _ => ("水平步长 (px)", "垂直步长 (px)"),
        };
        let is_mouse_move = preset.param == ParamKind::MouseMove;

        let mut root = div().flex().flex_col().gap_3().w_full().child(
            div()
                .debug_selector(|| "action-preset-select".into())
                .w_full()
                .child(Select::new(&self.preset_select).w_full()),
        );
        if !param_label.is_empty() {
            root = root.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(param_label),
                    )
                    .child(Input::new(&self.param_input)),
            );
        }
        if is_mouse_move || preset.param == ParamKind::FocusPoint {
            root = root.child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(x_label),
                            )
                            .child(Input::new(&self.dx_input)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(y_label),
                            )
                            .child(Input::new(&self.dy_input)),
                    ),
            );
        }
        root
    }
}

pub fn open_action_editor(
    app: &mut DeckApp,
    button: ButtonId,
    trigger: ButtonTrigger,
    window: &mut Window,
    cx: &mut Context<DeckApp>,
) {
    let profile_override = match app.scope {
        EditingScope::Global => None,
        EditingScope::Profile(ix) => app
            .profiles
            .profiles
            .get(ix)
            .and_then(|p| crate::pages::buttons::raw_override(p, button, trigger)),
    };
    let has_override = profile_override.is_some();
    let current = profile_override
        .cloned()
        .or_else(|| app.bindings.bindings.action_for(button, trigger).cloned());
    let editor = cx.new(|cx| ActionEditor::new(current, trigger, window, cx));
    let entity = cx.entity();

    window.open_dialog(cx, move |dialog, _, _| {
        let editor = editor.clone();
        let editor_ok = editor.clone();
        let entity = entity.clone();
        let mut footer = DialogFooter::new();
        if has_override {
            let restore_entity = entity.clone();
            footer = footer.child(
                div().mr_auto().child(
                    Button::new("restore-inherit")
                        .ghost()
                        .label("恢复继承全局")
                        .debug_selector(|| "dialog-restore-inherit".into())
                        .on_click(move |_, window, cx| {
                            restore_entity.update(cx, |this, cx| {
                                this.clear_override(button, trigger, window, cx);
                            });
                            window.close_dialog(cx);
                        }),
                ),
            );
        }
        dialog
            .title(format!("设置 {} · {}", button.label(), trigger.label()))
            .width(px(480.))
            .content(move |content, _, _| content.child(editor.clone()))
            .button_props(
                DialogButtonProps::default()
                    .ok_text("保存")
                    .cancel_text("取消")
                    .show_cancel(true),
            )
            .footer(
                footer
                    .child(DialogClose::new().trigger(|button| {
                        button
                            .outline()
                            .label("取消")
                            .debug_selector(|| "dialog-cancel".into())
                    }))
                    .child(
                        DialogAction::new().child(
                            Button::new("ok")
                                .primary()
                                .label("保存")
                                .debug_selector(|| "dialog-ok".into()),
                        ),
                    ),
            )
            .on_ok(move |_, window, cx| {
                let action = editor_ok.read(cx).build_action(cx);
                entity.update(cx, |this, cx| {
                    this.set_binding(button, trigger, action, window, cx);
                });
                true
            })
    });
}
