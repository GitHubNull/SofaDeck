use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use sofadec_core::{Action, ButtonId, ButtonTrigger};

use crate::app::{DeckApp, EditingScope};
use crate::pages::action_params::open_action_editor;

use super::highlight_blue;
use super::layout::{CARD_H, EXTRA_BUTTONS, compact_action_label, short_key_label};

#[derive(Clone, Copy, PartialEq, Eq)]
enum CellKind {
    Set,
    Overridden,
    Inherited,
    Blocked,
    Unset,
}

fn resolve_cell(app: &DeckApp, button: ButtonId, trigger: ButtonTrigger) -> (String, CellKind) {
    let global = app.bindings.bindings.action_for(button, trigger);
    let EditingScope::Profile(ix) = app.scope else {
        return match global {
            Some(action) => (compact_action_label(action), CellKind::Set),
            None => ("未设置".into(), CellKind::Unset),
        };
    };
    let raw = app
        .profiles
        .profiles
        .get(ix)
        .and_then(|p| super::raw_override(p, button, trigger));
    match raw {
        Some(Action::Disabled) => ("已屏蔽".into(), CellKind::Blocked),
        Some(action) => (compact_action_label(action), CellKind::Overridden),
        None => match global {
            Some(action) => (compact_action_label(action), CellKind::Inherited),
            None => ("未设置".into(), CellKind::Unset),
        },
    }
}

pub(crate) fn render_mapping_card(
    app: &DeckApp,
    button: ButtonId,
    cx: &mut Context<DeckApp>,
) -> Stateful<Div> {
    let theme = cx.theme();
    let accent = highlight_blue(cx);
    let selected = app.selected_button == button;
    let voice_enabled = app
        .settings
        .voice_slots
        .get(&button)
        .is_some_and(|slot| slot.enabled);

    let mut card = div()
        .id(("mapping-card", button as u8 as u64))
        .debug_selector(move || format!("mapping-card-{button:?}"))
        .w_full()
        .h(px(CARD_H))
        .px_2()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(if selected { accent } else { theme.border })
        .bg(if selected {
            accent.opacity(0.06)
        } else {
            theme.background
        })
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, _, cx| {
            this.selected_button = button;
            cx.notify();
        }));
    if selected {
        card = card.shadow(vec![gpui_kit::BoxShadow {
            color: accent.opacity(0.22),
            offset: point(px(0.), px(0.)),
            blur_radius: px(6.),
            spread_radius: px(1.),
            inset: false,
        }]);
    } else {
        card = card.hover(|s| s.border_color(accent.opacity(0.5)));
    }

    let mut title_row = div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(13.))
        .child(
            div()
                .text_size(px(11.))
                .line_height(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if selected { accent } else { theme.foreground })
                .child(short_key_label(button)),
        );
    if voice_enabled {
        title_row = title_row.child(
            div()
                .px_1()
                .rounded_sm()
                .bg(accent.opacity(0.12))
                .text_color(accent)
                .text_size(px(9.))
                .line_height(px(12.))
                .child("语音"),
        );
    }

    let mut cells = div().flex().gap_1().mt(px(2.));
    for trigger in ButtonTrigger::ALL {
        cells = cells.child(render_gesture_cell(app, button, *trigger, cx));
    }

    card.child(title_row).child(cells)
}

fn render_gesture_cell(
    app: &DeckApp,
    button: ButtonId,
    trigger: ButtonTrigger,
    cx: &mut Context<DeckApp>,
) -> Stateful<Div> {
    let theme = cx.theme();
    let accent = highlight_blue(cx);
    let (text, kind) = resolve_cell(app, button, trigger);
    let id = super::binding_key_id(button, trigger);

    let (bg, border, dashed, fg) = match kind {
        CellKind::Set => (
            theme.secondary.opacity(0.5),
            theme.border,
            false,
            theme.foreground,
        ),
        CellKind::Overridden => (
            accent.opacity(0.10),
            accent.opacity(0.65),
            false,
            theme.foreground,
        ),
        CellKind::Inherited => (
            theme.background,
            theme.border.opacity(0.8),
            false,
            theme.muted_foreground,
        ),
        CellKind::Blocked => (
            theme.muted.opacity(0.5),
            theme.border,
            true,
            theme.muted_foreground,
        ),
        CellKind::Unset => (
            theme.background,
            theme.border,
            true,
            theme.muted_foreground.opacity(0.8),
        ),
    };

    div()
        .id(("edit-binding", id))
        .debug_selector(move || format!("edit-binding-{id}"))
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(1.))
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.selected_button = button;
            open_action_editor(this, button, trigger, window, cx);
        }))
        .child(
            div()
                .h(px(10.))
                .text_size(px(9.))
                .line_height(px(10.))
                .text_center()
                .text_color(theme.muted_foreground)
                .child(trigger.label()),
        )
        .child(
            div()
                .h(px(16.))
                .px_1()
                .rounded_sm()
                .border_1()
                .when(dashed, |el| el.border_dashed())
                .border_color(border)
                .bg(bg)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.))
                .line_height(px(12.))
                .text_color(fg)
                .hover(|s| s.border_color(accent.opacity(0.8)))
                .child(
                    div()
                        .max_w_full()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(text),
                ),
        )
}

pub(crate) fn render_extra_slots(app: &DeckApp, cx: &mut Context<DeckApp>) -> Div {
    let muted_foreground = cx.theme().muted_foreground;
    let mut row = div().flex().gap_3();
    for button in EXTRA_BUTTONS {
        row = row.child(
            div()
                .flex_1()
                .min_w_0()
                .child(render_mapping_card(app, *button, cx)),
        );
    }
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_baseline()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("其他可绑定槽位"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(muted_foreground)
                        .child("以下槽位无对应实体按键，可在应用布局中按需覆盖"),
                ),
        )
        .child(row)
}
