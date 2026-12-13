use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::Icon;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::{DialogAction, DialogButtonProps, DialogClose, DialogFooter};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::{ActiveTheme, IndexPath, WindowExt};
use gpui_kit::*;
use sofadec_core::{Action, ButtonBindings, ButtonId, ButtonTrigger};

use crate::app::{DeckApp, EditingScope};

pub fn render(
    app: &mut DeckApp,
    _window: &mut Window,
    cx: &mut Context<DeckApp>,
) -> impl IntoElement {
    let theme = cx.theme().clone();
    let is_profile = matches!(app.scope, EditingScope::Profile(_));
    let effective = app.active_router().effective_bindings();

    let accent = highlight_blue(cx);
    let dpad_dir = match app.selected_button {
        ButtonId::Up => Some(PadDir::Top),
        ButtonId::Right => Some(PadDir::Right),
        ButtonId::Down => Some(PadDir::Bottom),
        ButtonId::Left => Some(PadDir::Left),
        _ => None,
    };
    // 146x146 inside px_2 (8px) + 1px body border puts the D-pad center at y = 1 + 8 + 73 = 82px,
    // concentric with the body's 82px top semicircle for a uniform 9px ring.
    let mut dpad = div()
        .debug_selector(|| "remote-dpad".into())
        .relative()
        .w(px(146.))
        .h(px(146.))
        .flex_shrink_0()
        .rounded_full()
        .border_1()
        .border_color(if dpad_dir.is_some() {
            accent.opacity(0.65)
        } else {
            theme.border
        })
        .bg(theme.background)
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .h(px(44.))
                .child(div().w(px(44.)))
                .child(pad_zone(app, ButtonId::Up, "▲", PadDir::Top, cx))
                .child(div().w(px(44.))),
        )
        .child(
            div()
                .flex()
                .h(px(56.))
                .items_center()
                .child(pad_zone(app, ButtonId::Left, "◀", PadDir::Left, cx))
                .child(remote_key(
                    app,
                    ButtonId::Ok,
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(key_glyph_color(app, ButtonId::Ok, cx))
                        .child("OK")
                        .into_any_element(),
                    KeySpec::circle(56.),
                    cx,
                ))
                .child(pad_zone(app, ButtonId::Right, "▶", PadDir::Right, cx)),
        )
        .child(
            div()
                .flex()
                .h(px(44.))
                .child(div().w(px(44.)))
                .child(pad_zone(app, ButtonId::Down, "▼", PadDir::Bottom, cx))
                .child(div().w(px(44.))),
        );
    if let Some(dir) = dpad_dir {
        dpad = dpad.shadow(vec![gpui_kit::BoxShadow {
            color: accent.opacity(0.28),
            offset: gpui_kit::point(px(0.), px(0.)),
            blur_radius: px(10.),
            spread_radius: px(1.),
            inset: false,
        }]);
        dpad = dpad.child(dpad_highlight(dir, accent));
    }

    let remote_body = div()
        .debug_selector(|| "remote-body".into())
        .w(px(164.))
        .px_2()
        .pt_2()
        .pb(px(124.))
        .rounded(px(82.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .flex()
        .flex_col()
        .items_center()
        .gap(px(13.))
        .child(dpad)
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .w_full()
                .px_1()
                .child(remote_key(
                    app,
                    ButtonId::Back,
                    lucide(
                        Lucide::ArrowLeft,
                        20.,
                        key_glyph_color(app, ButtonId::Back, cx),
                    ),
                    KeySpec::circle(52.),
                    cx,
                ))
                .child(remote_key(
                    app,
                    ButtonId::Mic,
                    assistant_dots(),
                    KeySpec::circle(52.).dark(),
                    cx,
                )),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .w_full()
                .px_1()
                .child(remote_key(
                    app,
                    ButtonId::Home,
                    lucide(Lucide::House, 20., key_glyph_color(app, ButtonId::Home, cx)),
                    KeySpec::circle(52.),
                    cx,
                ))
                .child(remote_key(
                    app,
                    ButtonId::VolumeMute,
                    lucide(
                        Lucide::VolumeX,
                        20.,
                        key_glyph_color(app, ButtonId::VolumeMute, cx),
                    ),
                    KeySpec::circle(52.),
                    cx,
                )),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .w_full()
                .child(remote_key(
                    app,
                    ButtonId::Youtube,
                    div()
                        .debug_selector(|| "remote-label-Youtube".into())
                        .text_size(px(9.))
                        .line_height(px(11.))
                        .whitespace_nowrap()
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(key_glyph_color(app, ButtonId::Youtube, cx))
                        .child("YouTube")
                        .into_any_element(),
                    KeySpec::circle(52.),
                    cx,
                ))
                .child(remote_key(
                    app,
                    ButtonId::Netflix,
                    div()
                        .debug_selector(|| "remote-label-Netflix".into())
                        .text_size(px(9.))
                        .line_height(px(11.))
                        .whitespace_nowrap()
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(key_glyph_color(app, ButtonId::Netflix, cx))
                        .child("NETFLIX")
                        .into_any_element(),
                    KeySpec::circle(52.),
                    cx,
                )),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .w_full()
                .px_1()
                .child(remote_key(
                    app,
                    ButtonId::Power,
                    lucide(
                        Lucide::Power,
                        16.,
                        key_glyph_color(app, ButtonId::Power, cx),
                    ),
                    KeySpec::circle(38.),
                    cx,
                ))
                .child(
                    div()
                        .w(px(38.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .w(px(9.))
                                .h(px(2.))
                                .rounded_full()
                                .bg(theme.muted_foreground),
                        ),
                )
                .child(remote_key(
                    app,
                    ButtonId::Tv,
                    input_source_icon(16., key_glyph_color(app, ButtonId::Tv, cx)),
                    KeySpec::circle(38.),
                    cx,
                )),
        );

    let volume_rocker = div()
        .mt(px(135.))
        .w(px(24.))
        .rounded_full()
        .border_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(remote_key(
            app,
            ButtonId::VolumeUp,
            div()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .text_color(key_glyph_color(app, ButtonId::VolumeUp, cx))
                .child("+")
                .into_any_element(),
            KeySpec::rect(22., 36.),
            cx,
        ))
        .child(div().h(px(1.)).w_full().bg(theme.border))
        .child(remote_key(
            app,
            ButtonId::VolumeDown,
            div()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .text_color(key_glyph_color(app, ButtonId::VolumeDown, cx))
                .child("−")
                .into_any_element(),
            KeySpec::rect(22., 36.),
            cx,
        ));

    let remote = div()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex()
                .items_start()
                .gap_2()
                .child(remote_body)
                .child(volume_rocker),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("按真实 Google 遥控器布局排列；右侧为音量键，更多按键见下表"),
        );

    let mut gestures = div().flex().flex_col().gap_3().flex_1();
    for trigger in ButtonTrigger::ALL {
        let action = match (app.scope, trigger) {
            (EditingScope::Global, _) => app
                .bindings
                .bindings
                .action_for(app.selected_button, *trigger),
            (EditingScope::Profile(_), ButtonTrigger::SingleClick) => {
                effective.action_for(app.selected_button, ButtonTrigger::SingleClick)
            }
            (EditingScope::Profile(_), _) => effective.action_for(app.selected_button, *trigger),
        };
        let is_overridden = match app.scope {
            EditingScope::Profile(ix) => app
                .profiles
                .profiles
                .get(ix)
                .map(|p| match trigger {
                    ButtonTrigger::SingleClick => {
                        p.overrides.bindings.contains_key(&app.selected_button)
                    }
                    ButtonTrigger::DoubleClick => p
                        .overrides
                        .secondary_bindings
                        .get(&app.selected_button)
                        .and_then(|s| s.double_click.as_ref())
                        .is_some(),
                    ButtonTrigger::LongPress => p
                        .overrides
                        .secondary_bindings
                        .get(&app.selected_button)
                        .and_then(|s| s.long_press.as_ref())
                        .is_some(),
                })
                .unwrap_or(false),
            EditingScope::Global => true,
        };

        let action_label = action.map(Action::label).unwrap_or_else(|| {
            if is_profile && !is_overridden {
                "（继承全局）".into()
            } else {
                "未设置".into()
            }
        });

        let btn = app.selected_button;
        let trig = *trigger;
        let mut row = div()
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("{} {}", btn.label(), trig.label())),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(action_label),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new(("edit", binding_key_id(btn, trig)))
                            .outline()
                            .compact()
                            .label("编辑")
                            .debug_selector(move || {
                                format!("edit-binding-{}", binding_key_id(btn, trig))
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                open_action_editor(this, btn, trig, window, cx);
                            })),
                    )
                    .child(
                        Button::new(("clear", binding_key_id(btn, trig)))
                            .ghost()
                            .compact()
                            .label(if is_profile && is_overridden {
                                "清除覆盖"
                            } else {
                                "清除"
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.set_binding(btn, trig, None, window, cx);
                            })),
                    ),
            );
        if is_profile && is_overridden {
            row = row.border_color(theme.primary.opacity(0.6));
        }
        gestures = gestures.child(row);
    }

    let mut table = div()
        .mt_4()
        .w_full()
        .flex()
        .flex_col()
        .rounded_lg()
        .border_1()
        .border_color(theme.border)
        .overflow_hidden();
    table = table.child(
        div()
            .px_3()
            .py_2()
            .bg(theme.muted.opacity(0.5))
            .flex()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .child(div().w(px(140.)).child("按键"))
            .child(div().flex_1().child("单击"))
            .child(div().flex_1().child("双击"))
            .child(div().flex_1().child("长按")),
    );
    for (row_ix, button) in ButtonId::ALL.iter().enumerate() {
        let selected = *button == app.selected_button;
        let mut row = div()
            .id(("btn-row", row_ix))
            .px_3()
            .py_2()
            .border_t_1()
            .border_color(theme.border)
            .bg(if selected {
                theme.list_active
            } else {
                theme.background
            })
            .hover(|s| s.bg(theme.list_hover))
            .cursor_pointer()
            .flex()
            .text_sm()
            .child(
                div()
                    .w(px(140.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(button.label()),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected_button = *button;
                cx.notify();
            }));
        for trigger in ButtonTrigger::ALL {
            let action = if is_profile {
                effective.action_for(*button, *trigger)
            } else {
                app.bindings.bindings.action_for(*button, *trigger)
            };
            let label = action.map(|a| a.label()).unwrap_or_else(|| "—".into());
            row = row.child(
                div()
                    .flex_1()
                    .text_color(theme.muted_foreground)
                    .child(label),
            );
        }
        table = table.child(row);
    }

    div()
        .p_6()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .text_xl()
                                .font_weight(FontWeight::BOLD)
                                .child("按键映射"),
                        )
                        .child(Select::new(&app.scope_select).w(px(180.))),
                )
                .child(if !is_profile {
                    Button::new("reset-defaults")
                        .outline()
                        .compact()
                        .label("恢复默认映射")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.bindings.bindings = ButtonBindings::default_bindings();
                            this.commit(window, cx);
                        }))
                        .into_any_element()
                } else {
                    div().into_any_element()
                }),
        )
        .child(
            div().flex().gap_5().items_start().child(remote).child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("正在编辑：{}", app.selected_button.label())),
                    )
                    .child(gestures),
            ),
        )
        .child(table)
}

pub fn binding_key_id(button: ButtonId, trigger: ButtonTrigger) -> u64 {
    let b = button as u8 as u64;
    let t = match trigger {
        ButtonTrigger::SingleClick => 0,
        ButtonTrigger::DoubleClick => 1,
        ButtonTrigger::LongPress => 2,
    };
    b * 4 + t
}

#[derive(Clone, Copy)]
struct KeySpec {
    w: f32,
    h: f32,
    round: bool,
    dark: bool,
}

impl KeySpec {
    fn circle(size: f32) -> Self {
        Self {
            w: size,
            h: size,
            round: true,
            dark: false,
        }
    }

    fn rect(w: f32, h: f32) -> Self {
        Self {
            w,
            h,
            round: false,
            dark: false,
        }
    }

    fn dark(mut self) -> Self {
        self.dark = true;
        self
    }
}

#[derive(Clone, Copy)]
enum PadDir {
    Top,
    Bottom,
    Left,
    Right,
}

fn highlight_blue(cx: &gpui_kit::App) -> gpui_kit::Hsla {
    if cx.theme().is_dark() {
        gpui_kit::rgb(0x60a5fa).into()
    } else {
        gpui_kit::rgb(0x2563eb).into()
    }
}

fn key_glyph_color(app: &DeckApp, button: ButtonId, cx: &gpui_kit::App) -> gpui_kit::Hsla {
    if app.selected_button == button {
        highlight_blue(cx)
    } else {
        cx.theme().foreground
    }
}

const DPAD_ARC_TOP_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144"><path d="M72 72 L22.9 22.9 A69.5 69.5 0 0 1 121.1 22.9 Z" fill="currentColor" fill-opacity="0.14"/><path d="M22.9 22.9 A69.5 69.5 0 0 1 121.1 22.9" fill="none" stroke="currentColor" stroke-width="3.5" stroke-linecap="round"/></svg>"#;
const DPAD_ARC_RIGHT_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144"><path d="M72 72 L121.1 22.9 A69.5 69.5 0 0 1 121.1 121.1 Z" fill="currentColor" fill-opacity="0.14"/><path d="M121.1 22.9 A69.5 69.5 0 0 1 121.1 121.1" fill="none" stroke="currentColor" stroke-width="3.5" stroke-linecap="round"/></svg>"#;
const DPAD_ARC_BOTTOM_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144"><path d="M72 72 L121.1 121.1 A69.5 69.5 0 0 1 22.9 121.1 Z" fill="currentColor" fill-opacity="0.14"/><path d="M121.1 121.1 A69.5 69.5 0 0 1 22.9 121.1" fill="none" stroke="currentColor" stroke-width="3.5" stroke-linecap="round"/></svg>"#;
const DPAD_ARC_LEFT_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144"><path d="M72 72 L22.9 121.1 A69.5 69.5 0 0 1 22.9 22.9 Z" fill="currentColor" fill-opacity="0.14"/><path d="M22.9 121.1 A69.5 69.5 0 0 1 22.9 22.9" fill="none" stroke="currentColor" stroke-width="3.5" stroke-linecap="round"/></svg>"#;

fn dpad_highlight(dir: PadDir, color: gpui_kit::Hsla) -> AnyElement {
    let svg = match dir {
        PadDir::Top => DPAD_ARC_TOP_SVG,
        PadDir::Right => DPAD_ARC_RIGHT_SVG,
        PadDir::Bottom => DPAD_ARC_BOTTOM_SVG,
        PadDir::Left => DPAD_ARC_LEFT_SVG,
    };
    div()
        .debug_selector(|| "remote-dpad-highlight".into())
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(Icon::default().data(svg).size(px(144.)).text_color(color))
        .into_any_element()
}

fn lucide(name: Lucide, size: f32, color: gpui_kit::Hsla) -> AnyElement {
    Icon::new(name)
        .size(px(size))
        .text_color(color)
        .into_any_element()
}

const INPUT_SOURCE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m10 16 4-4-4-4"/><path d="M3 12h11"/><path d="M3 8V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-3"/></svg>"#;

fn input_source_icon(size: f32, color: gpui_kit::Hsla) -> AnyElement {
    Icon::default()
        .data(INPUT_SOURCE_SVG)
        .size(px(size))
        .text_color(color)
        .into_any_element()
}

fn assistant_dot(name: &'static str, size: f32, color: u32, left: f32, top: f32) -> gpui_kit::Div {
    div()
        .debug_selector(move || name.into())
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(size))
        .h(px(size))
        .rounded_full()
        .bg(gpui_kit::rgb(color))
}

fn assistant_dots() -> AnyElement {
    div()
        .relative()
        .size_full()
        .child(assistant_dot(
            "assistant-dot-blue",
            12.5,
            0x4285f4,
            12.9,
            14.9,
        ))
        .child(assistant_dot(
            "assistant-dot-red",
            6.3,
            0xea4335,
            26.1,
            20.3,
        ))
        .child(assistant_dot(
            "assistant-dot-green",
            3.4,
            0x34a853,
            31.7,
            18.4,
        ))
        .child(assistant_dot(
            "assistant-dot-yellow",
            6.8,
            0xfbbc05,
            25.8,
            27.6,
        ))
        .into_any_element()
}

fn pad_zone(
    app: &DeckApp,
    button: ButtonId,
    glyph: &'static str,
    dir: PadDir,
    cx: &mut Context<DeckApp>,
) -> AnyElement {
    let theme = cx.theme();
    let selected = app.selected_button == button;
    // Zones stay fully transparent: GPUI clips children to the rectangular bounds
    // of overflow_hidden parents, so any zone background would leak past the ring.
    let mut el = div()
        .id((
            "remote-key",
            binding_key_id(button, ButtonTrigger::SingleClick),
        ))
        .debug_selector(move || format!("remote-key-{button:?}"))
        .flex()
        .text_xs()
        .font_weight(if selected {
            FontWeight::BOLD
        } else {
            FontWeight::SEMIBOLD
        })
        .text_color(if selected {
            highlight_blue(cx)
        } else {
            theme.muted_foreground
        })
        .cursor_pointer()
        .hover(|s| s.text_color(highlight_blue(cx)))
        .child(glyph)
        .on_click(cx.listener(move |this, _, _, cx| {
            this.selected_button = button;
            cx.notify();
        }));
    el = match dir {
        PadDir::Top => el.w(px(56.)).h(px(44.)).flex_col().items_center().pt_1(),
        PadDir::Bottom => el
            .w(px(56.))
            .h(px(44.))
            .flex_col()
            .items_center()
            .justify_end()
            .pb_1(),
        PadDir::Left => el.w(px(44.)).h(px(56.)).items_center().pl_1(),
        PadDir::Right => el.w(px(44.)).h(px(56.)).items_center().justify_end().pr_1(),
    };
    el.into_any_element()
}

fn remote_key(
    app: &DeckApp,
    button: ButtonId,
    content: AnyElement,
    spec: KeySpec,
    cx: &mut Context<DeckApp>,
) -> AnyElement {
    let theme = cx.theme();
    let selected = app.selected_button == button;
    let accent = highlight_blue(cx);
    let base_bg: gpui_kit::Hsla = if selected && spec.dark {
        gpui_kit::rgb(0x1e3a8a).opacity(0.55).into()
    } else if selected {
        gpui_kit::rgb(0x3b82f6)
            .opacity(if theme.is_dark() { 0.30 } else { 0.16 })
            .into()
    } else if spec.dark {
        gpui_kit::rgb(0x202124).into()
    } else {
        theme.background
    };
    let mut el = div()
        .id((
            "remote-key",
            binding_key_id(button, ButtonTrigger::SingleClick),
        ))
        .debug_selector(move || format!("remote-key-{button:?}"))
        .w(px(spec.w))
        .h(px(spec.h))
        .border_1()
        .border_color(if selected { accent } else { theme.border })
        .bg(base_bg)
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| {
            if selected {
                s.border_color(accent)
            } else {
                s.border_color(accent).bg(theme.list_hover)
            }
        })
        .child(content)
        .on_click(cx.listener(move |this, _, _, cx| {
            this.selected_button = button;
            cx.notify();
        }));
    if selected {
        el = el.shadow(vec![
            gpui_kit::BoxShadow {
                color: accent.opacity(0.45),
                offset: gpui_kit::point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(2.),
                inset: false,
            },
            gpui_kit::BoxShadow {
                color: accent.opacity(0.32),
                offset: gpui_kit::point(px(0.), px(0.)),
                blur_radius: px(10.),
                spread_radius: px(1.),
                inset: false,
            },
        ]);
    }
    if spec.round {
        el = el.rounded_full();
    }
    el.into_any_element()
}

fn presets() -> &'static [(&'static str, Action)] {
    static PRESETS: std::sync::LazyLock<Vec<(&'static str, Action)>> =
        std::sync::LazyLock::new(|| {
            vec![
                ("无动作 / 清除", Action::Disabled),
                ("Esc", Action::Escape),
                ("回车 Enter", Action::Return),
                ("方向键 ↑", Action::ArrowUp),
                ("方向键 ↓", Action::ArrowDown),
                ("方向键 ←", Action::ArrowLeft),
                ("方向键 →", Action::ArrowRight),
                ("退格 Backspace", Action::DeleteBackward),
                ("显示桌面 (Super+D)", Action::ShowDesktop),
                ("右键菜单 (Menu)", Action::ContextMenu),
                ("切换应用 (Alt+Tab)", Action::AppSwitcher),
                ("系统音量 +", Action::SystemVolumeUp),
                ("系统音量 −", Action::SystemVolumeDown),
                ("系统静音", Action::SystemVolumeMute),
                ("播放 / 暂停", Action::PlayPause),
                ("鼠标左键单击", Action::MouseLeftClick),
                ("鼠标右键单击", Action::MouseRightClick),
                ("鼠标中键单击", Action::MouseMiddleClick),
                ("鼠标滚轮向上", Action::MouseWheelUp),
                ("鼠标滚轮向下", Action::MouseWheelDown),
                (
                    "组合键: Ctrl+C 复制",
                    Action::KeyCombo {
                        keys: vec![
                            sofadec_platform::OutKey::LeftCtrl,
                            sofadec_platform::OutKey::C,
                        ],
                    },
                ),
                (
                    "组合键: Ctrl+V 粘贴",
                    Action::KeyCombo {
                        keys: vec![
                            sofadec_platform::OutKey::LeftCtrl,
                            sofadec_platform::OutKey::V,
                        ],
                    },
                ),
                (
                    "组合键: Ctrl+Z 撤销",
                    Action::KeyCombo {
                        keys: vec![
                            sofadec_platform::OutKey::LeftCtrl,
                            sofadec_platform::OutKey::Z,
                        ],
                    },
                ),
                (
                    "组合键: Ctrl+T 新标签页",
                    Action::KeyCombo {
                        keys: vec![
                            sofadec_platform::OutKey::LeftCtrl,
                            sofadec_platform::OutKey::T,
                        ],
                    },
                ),
                (
                    "组合键: Ctrl+W 关闭标签页",
                    Action::KeyCombo {
                        keys: vec![
                            sofadec_platform::OutKey::LeftCtrl,
                            sofadec_platform::OutKey::W,
                        ],
                    },
                ),
                (
                    "组合键: Ctrl+Shift+T 恢复标签页",
                    Action::KeyCombo {
                        keys: vec![
                            sofadec_platform::OutKey::LeftCtrl,
                            sofadec_platform::OutKey::LeftShift,
                            sofadec_platform::OutKey::T,
                        ],
                    },
                ),
                (
                    "组合键: Alt+F4 关闭窗口",
                    Action::KeyCombo {
                        keys: vec![
                            sofadec_platform::OutKey::LeftAlt,
                            sofadec_platform::OutKey::F4,
                        ],
                    },
                ),
                (
                    "组合键: F5 刷新",
                    Action::KeyCombo {
                        keys: vec![sofadec_platform::OutKey::F5],
                    },
                ),
                (
                    "组合键: F11 全屏",
                    Action::KeyCombo {
                        keys: vec![sofadec_platform::OutKey::F11],
                    },
                ),
                (
                    "自定义组合键…",
                    Action::KeyCombo {
                        keys: vec![sofadec_platform::OutKey::F13],
                    },
                ),
                (
                    "启动应用…",
                    Action::LaunchApp {
                        target: String::new(),
                    },
                ),
                ("鼠标移动…", Action::MouseMove { dx: 40, dy: 0 }),
            ]
        });
    &PRESETS
}

struct ActionEditor {
    preset_select: Entity<SelectState<SearchableVec<String>>>,
    param_input: Entity<InputState>,
    dx_input: Entity<InputState>,
    dy_input: Entity<InputState>,
}

impl ActionEditor {
    fn new(initial: Option<Action>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let labels: Vec<String> = presets().iter().map(|(l, _)| l.to_string()).collect();
        let (selected, param, dx, dy) = match initial {
            Some(Action::LaunchApp { target }) => (29, target, "40".into(), "0".into()),
            Some(Action::MouseMove { dx, dy }) => {
                (30, String::new(), dx.to_string(), dy.to_string())
            }
            Some(action) => {
                let ix = presets()
                    .iter()
                    .position(|(_, p)| *p == action)
                    .unwrap_or(28);
                (ix, String::new(), "40".into(), "0".into())
            }
            None => (0, String::new(), "40".into(), "0".into()),
        };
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
                .placeholder("例如: google-chrome 或 LCtrl+LShift+S")
                .default_value(param)
        });
        let dx_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("水平步长，如 40")
                .default_value(dx)
        });
        let dy_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("垂直步长，如 0")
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
            preset_select,
            param_input,
            dx_input,
            dy_input,
        }
    }

    fn selected_preset(&self, cx: &App) -> &'static (&'static str, Action) {
        let label = self
            .preset_select
            .read(cx)
            .selected_value()
            .cloned()
            .unwrap_or_default();
        presets()
            .iter()
            .find(|(l, _)| *l == label)
            .unwrap_or(&presets()[0])
    }

    fn build_action(&self, cx: &App) -> Option<Action> {
        let (_, template) = self.selected_preset(cx);
        match template {
            Action::Disabled => None,
            Action::KeyCombo { keys } if keys == &[sofadec_platform::OutKey::F13] => {
                let text = self.param_input.read(cx).value();
                parse_combo(&text).or_else(|| {
                    Some(Action::KeyCombo {
                        keys: vec![sofadec_platform::OutKey::F13],
                    })
                })
            }
            Action::LaunchApp { .. } => {
                let target = self.param_input.read(cx).value().trim().to_string();
                if target.is_empty() {
                    None
                } else {
                    Some(Action::LaunchApp { target })
                }
            }
            Action::MouseMove { .. } => {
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
            other => Some(other.clone()),
        }
    }
}

impl Render for ActionEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (_, template) = self.selected_preset(cx);
        let param_label = match template {
            Action::KeyCombo { .. } => {
                "组合键（格式: Ctrl+Shift+字母，支持 A-Z / F1-F24 / 方向键 / 空格等）"
            }
            Action::LaunchApp { .. } => "启动命令或桌面应用名（例如 google-chrome、nemo、spotify）",
            _ => "",
        };
        let is_mouse_move = matches!(template, Action::MouseMove { .. });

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
        if is_mouse_move {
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
                                    .child("水平步长 (px)"),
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
                                    .child("垂直步长 (px)"),
                            )
                            .child(Input::new(&self.dy_input)),
                    ),
            );
        }
        root
    }
}

fn parse_combo(text: &str) -> Option<Action> {
    let mut keys = Vec::new();
    for part in text.split(['+', ' ']).filter(|s| !s.is_empty()) {
        let norm = part.trim().to_lowercase();
        let key = match norm.as_str() {
            "ctrl" | "lctrl" | "left_ctrl" => sofadec_platform::OutKey::LeftCtrl,
            "rctrl" | "right_ctrl" => sofadec_platform::OutKey::RightCtrl,
            "alt" | "lalt" | "left_alt" => sofadec_platform::OutKey::LeftAlt,
            "shift" | "lshift" | "left_shift" => sofadec_platform::OutKey::LeftShift,
            "super" | "win" | "meta" | "lsuper" | "left_super" => {
                sofadec_platform::OutKey::LeftSuper
            }
            "up" => sofadec_platform::OutKey::Up,
            "down" => sofadec_platform::OutKey::Down,
            "left" => sofadec_platform::OutKey::Left,
            "right" => sofadec_platform::OutKey::Right,
            "space" => sofadec_platform::OutKey::Space,
            "enter" | "return" => sofadec_platform::OutKey::Return,
            "esc" | "escape" => sofadec_platform::OutKey::Escape,
            "tab" => sofadec_platform::OutKey::Tab,
            "backspace" => sofadec_platform::OutKey::Backspace,
            "delete" => sofadec_platform::OutKey::Delete,
            "home" => sofadec_platform::OutKey::Home,
            "end" => sofadec_platform::OutKey::End,
            "pageup" => sofadec_platform::OutKey::PageUp,
            "pagedown" => sofadec_platform::OutKey::PageDown,
            single if single.len() == 1 => {
                let ch = single.chars().next()?;
                sofadec_platform::OutKey::ALL
                    .iter()
                    .copied()
                    .find(|k| k.label().to_lowercase() == single && ch.is_ascii_alphanumeric())?
            }
            fkey if fkey.starts_with('f') => {
                let n: u8 = fkey[1..].parse().ok()?;
                if !(1..=24).contains(&n) {
                    return None;
                }
                sofadec_platform::OutKey::ALL
                    .iter()
                    .copied()
                    .find(|k| k.label() == format!("F{n}"))?
            }
            _ => return None,
        };
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    if keys.is_empty() {
        None
    } else {
        Some(Action::KeyCombo { keys })
    }
}

fn open_action_editor(
    app: &mut DeckApp,
    button: ButtonId,
    trigger: ButtonTrigger,
    window: &mut Window,
    cx: &mut Context<DeckApp>,
) {
    let effective = app.active_router().effective_bindings();
    let current = match app.scope {
        EditingScope::Global => app.bindings.bindings.action_for(button, trigger),
        EditingScope::Profile(_) => effective.action_for(button, trigger),
    };
    let editor = cx.new(|cx| ActionEditor::new(current.cloned(), window, cx));
    let entity = cx.entity();

    window.open_dialog(cx, move |dialog, _, _| {
        let editor = editor.clone();
        let editor_ok = editor.clone();
        let entity = entity.clone();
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
                DialogFooter::new()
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
}
