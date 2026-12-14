use gpui_kit::component::ActiveTheme;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::switch::Switch;
use gpui_kit::*;
use sofadec_core::{ButtonId, VoiceMode};
use sofadec_engine::VoiceSessionState;

use crate::app::DeckApp;

pub fn button_key(button: ButtonId) -> String {
    format!("{button:?}").to_lowercase()
}

pub fn render_card(app: &DeckApp, cx: &mut Context<DeckApp>) -> impl IntoElement {
    let theme = cx.theme().clone();
    let mut slots: Vec<(ButtonId, sofadec_core::VoiceSlotSettings)> = app
        .settings
        .voice_slots
        .iter()
        .map(|(button, slot)| (*button, *slot))
        .collect();
    slots.sort_by_key(|(button, _)| button_key(*button));

    let available: Vec<ButtonId> = ButtonId::ALL
        .iter()
        .copied()
        .filter(|button| !app.settings.voice_slots.contains_key(button))
        .collect();

    let mut slot_list = div().flex().flex_col().gap_3();
    if slots.is_empty() {
        slot_list = slot_list.child(
            div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child("尚未启用语音键，可在下方添加「语音」或其他遥控器按键。"),
        );
    }
    for (button, slot) in slots {
        slot_list = slot_list.child(render_slot_row(button, slot, cx));
    }

    let mut add_row = div().flex().flex_wrap().items_center().gap_2().child(
        div()
            .text_sm()
            .text_color(theme.muted_foreground)
            .child("添加语音键："),
    );
    for button in available {
        let key = button_key(button);
        add_row = add_row.child(
            div()
                .debug_selector({
                    let id = format!("voice-add-{key}");
                    move || id.clone()
                })
                .child(
                    Button::new(format!("voice-add-btn-{key}"))
                        .outline()
                        .compact()
                        .label(format!("+ {}", button.label()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.add_voice_slot(button, cx);
                        })),
                ),
        );
    }

    div()
        .p_5()
        .rounded_lg()
        .border_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .flex()
        .flex_col()
        .gap_4()
        .child(div().font_weight(FontWeight::SEMIBOLD).child("语音槽位与采集"))
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("短按（<550ms）锁存继续说话、再按一次结束；长按（≥550ms）松手即结束。语音识别与虚拟麦克风出口将在 v0.4.2 提供，当前自动回退为本地 WAV。"),
        )
        .child(slot_list)
        .child(add_row)
        .child(render_session_hint(app, cx))
}

fn render_slot_row(
    button: ButtonId,
    slot: sofadec_core::VoiceSlotSettings,
    cx: &mut Context<DeckApp>,
) -> impl IntoElement {
    let theme = cx.theme();
    let key = button_key(button);
    let mut mode_group = div().flex().items_center().gap_1();
    for mode in VoiceMode::ALL {
        let mode_key = format!("{mode:?}").to_lowercase();
        let selected = slot.mode == mode;
        let btn = Button::new(format!("voice-slot-mode-btn-{key}-{mode_key}"))
            .compact()
            .label(mode.label())
            .accessibility_label(format!("{} 出口模式 {}", button.label(), mode.label()));
        let btn = if selected { btn.primary() } else { btn.ghost() };
        mode_group = mode_group.child(
            div()
                .debug_selector({
                    let id = format!("voice-slot-mode-{key}-{mode_key}");
                    move || id.clone()
                })
                .child(btn.on_click(cx.listener(move |this, _, _, cx| {
                    this.set_voice_slot_mode(button, mode, cx);
                }))),
        );
    }

    div()
        .p_3()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .child(button.label()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .debug_selector({
                                    let id = format!("voice-slot-remove-{key}");
                                    move || id.clone()
                                })
                                .child(
                                    Button::new(format!("voice-slot-remove-btn-{key}"))
                                        .ghost()
                                        .compact()
                                        .label("移除")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.remove_voice_slot(button, cx);
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .debug_selector({
                                    let id = format!("voice-slot-enable-{key}-control");
                                    move || id.clone()
                                })
                                .child(
                                    Switch::new(format!("voice-slot-enable-switch-{key}"))
                                        .accessibility_label(format!("启用 {}", button.label()))
                                        .checked(slot.enabled)
                                        .on_change(cx.listener(
                                            move |this, checked: &bool, _, cx| {
                                                this.set_voice_slot_enabled(button, *checked, cx);
                                            },
                                        )),
                                ),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(mode_group)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("短按锁存"),
                        )
                        .child(
                            div()
                                .debug_selector({
                                    let id = format!("voice-slot-latch-{key}-control");
                                    move || id.clone()
                                })
                                .child(
                                    Switch::new(format!("voice-slot-latch-switch-{key}"))
                                        .accessibility_label(format!("{} 短按锁存", button.label()))
                                        .checked(slot.latch)
                                        .on_change(cx.listener(
                                            move |this, checked: &bool, _, cx| {
                                                this.set_voice_slot_latch(button, *checked, cx);
                                            },
                                        )),
                                ),
                        ),
                ),
        )
}

fn render_session_hint(app: &DeckApp, cx: &mut Context<DeckApp>) -> impl IntoElement {
    let theme = cx.theme();
    let text = match app.voice_session_state {
        VoiceSessionState::Idle => format!(
            "单次最长录制 {} 秒，超出自动保存；音频仅在本地处理。",
            app.settings.voice_capture.max_duration_secs
        ),
        VoiceSessionState::Open { button } => {
            format!(
                "正在采集 {}：长按松手即结束，短按则进入锁存。",
                button.label()
            )
        }
        VoiceSessionState::Latched { button } => {
            format!(
                "{} 已锁存，正在继续说话；再按一次该键结束。",
                button.label()
            )
        }
    };
    div()
        .debug_selector(|| "voice-session-hint".into())
        .text_xs()
        .text_color(theme.muted_foreground)
        .child(text)
}
