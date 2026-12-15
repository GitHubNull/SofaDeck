mod card;
#[doc(hidden)]
pub mod layout;
mod remote;

use gpui_kit::component::ActiveTheme;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::select::Select;
use gpui_kit::*;
use sofadec_core::{Action, ButtonBindings, ButtonId, ButtonTrigger};

use crate::app::{DeckApp, EditingScope};
use crate::pages::profiles::open_profile_dialog;

pub fn binding_key_id(button: ButtonId, trigger: ButtonTrigger) -> u64 {
    let b = button as u8 as u64;
    let t = match trigger {
        ButtonTrigger::SingleClick => 0,
        ButtonTrigger::DoubleClick => 1,
        ButtonTrigger::LongPress => 2,
    };
    b * 4 + t
}

pub(crate) fn raw_override(
    profile: &sofadec_core::AppProfile,
    button: ButtonId,
    trigger: ButtonTrigger,
) -> Option<&Action> {
    match trigger {
        ButtonTrigger::SingleClick => profile.overrides.bindings.get(&button),
        ButtonTrigger::DoubleClick => profile
            .overrides
            .secondary_bindings
            .get(&button)
            .and_then(|s| s.double_click.as_ref()),
        ButtonTrigger::LongPress => profile
            .overrides
            .secondary_bindings
            .get(&button)
            .and_then(|s| s.long_press.as_ref()),
    }
}

pub(crate) fn highlight_blue(cx: &gpui_kit::App) -> gpui_kit::Hsla {
    if cx.theme().is_dark() {
        gpui_kit::rgb(0x60a5fa).into()
    } else {
        gpui_kit::rgb(0x2563eb).into()
    }
}

pub fn render(
    app: &mut DeckApp,
    _window: &mut Window,
    cx: &mut Context<DeckApp>,
) -> impl IntoElement {
    let theme = cx.theme();
    let profile_ix = match app.scope {
        EditingScope::Global => None,
        EditingScope::Profile(ix) => Some(ix),
    };
    let hint = if profile_ix.is_some() {
        "正在配置当前应用布局：未覆盖的按键与手势自动继承「全局默认」，在编辑器中选择「无动作」可屏蔽该手势。"
    } else {
        "正在配置全局默认映射；可切换或新增应用布局按前台应用覆盖。点击卡片上的单击 / 双击 / 长按格即可编辑。"
    };

    let mut actions = div().flex().items_center().gap_2().child(
        Button::new("add-app")
            .outline()
            .compact()
            .label("+ 添加应用")
            .debug_selector(|| "buttons-add-app".into())
            .on_click(cx.listener(|this, _, window, cx| {
                open_profile_dialog(this, Some(usize::MAX), true, window, cx);
            })),
    );
    if let Some(ix) = profile_ix {
        let profile_name = app
            .profiles
            .profiles
            .get(ix)
            .map(|p| p.name.clone())
            .unwrap_or_default();
        actions = actions.child(
            Button::new("remove-app")
                .ghost()
                .compact()
                .label("移除该应用")
                .text_color(theme.red)
                .debug_selector(|| "buttons-remove-app".into())
                .on_click(cx.listener(move |this, _, window, cx| {
                    if ix < this.profiles.profiles.len() {
                        this.profiles.profiles.remove(ix);
                    }
                    this.scope = EditingScope::Global;
                    this.pending_toast = Some(format!("已移除应用布局「{profile_name}」"));
                    this.commit(window, cx);
                })),
        );
    } else {
        actions = actions.child(
            Button::new("reset-defaults")
                .outline()
                .compact()
                .label("恢复默认映射")
                .debug_selector(|| "buttons-reset-defaults".into())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.bindings.bindings = ButtonBindings::default_bindings();
                    this.commit(window, cx);
                })),
        );
    }

    div()
        .p_5()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::BOLD)
                                .child("按键映射"),
                        )
                        .child(
                            div()
                                .debug_selector(|| "buttons-scope-select".into())
                                .child(Select::new(&app.scope_select).w(px(170.))),
                        ),
                )
                .child(actions),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(hint),
        )
        .child(remote::render_board(app, cx))
        .child(card::render_extra_slots(app, cx))
}

impl DeckApp {
    pub fn set_binding(
        &mut self,
        button: ButtonId,
        trigger: ButtonTrigger,
        action: Option<Action>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.scope {
            EditingScope::Global => self.bindings.bindings.set(button, trigger, action),
            EditingScope::Profile(ix) => {
                if let Some(profile) = self.profiles.profiles.get_mut(ix) {
                    profile.overrides.set(
                        button,
                        trigger,
                        Some(action.unwrap_or(Action::Disabled)),
                    );
                }
            }
        }
        self.commit(window, cx);
    }

    pub fn clear_override(
        &mut self,
        button: ButtonId,
        trigger: ButtonTrigger,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let EditingScope::Profile(ix) = self.scope {
            if let Some(profile) = self.profiles.profiles.get_mut(ix) {
                profile.overrides.set(button, trigger, None);
            }
            self.commit(window, cx);
        }
    }
}
