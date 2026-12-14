use gpui_kit::component::ActiveTheme;
use gpui_kit::component::WindowExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::{DialogAction, DialogButtonProps, DialogClose, DialogFooter};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::*;
use sofadec_core::AsrCorrection;

use crate::app::DeckApp;

pub fn render_row(app: &DeckApp, cx: &mut Context<DeckApp>) -> impl IntoElement {
    let theme = cx.theme();
    let count = app.settings.asr.corrections.len();
    let summary = if count == 0 {
        "未配置。可纠正同音错字（如「复制没有问题 => 复测没有问题」）或替换英文术语。".to_string()
    } else {
        format!("已配置 {count} 条规则（中文按拼音匹配同音词，英文不区分大小写）。")
    };

    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .child("识别纠正规则"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(summary),
                ),
        )
        .child(
            div()
                .debug_selector(|| "asr-corrections-open".into())
                .child(
                    Button::new("asr-corrections-open-btn")
                        .outline()
                        .compact()
                        .label("管理规则")
                        .accessibility_label("管理识别纠正规则")
                        .on_click(
                            cx.listener(|this, _, window, cx| {
                                this.open_asr_corrections(window, cx)
                            }),
                        ),
                ),
        )
}

pub fn parse_corrections(text: &str) -> Vec<AsrCorrection> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let (from, to) = line.split_once("=>")?;
            let from = from.trim();
            let to = to.trim();
            if from.is_empty() || to.is_empty() {
                return None;
            }
            Some(AsrCorrection {
                from: from.to_string(),
                to: to.to_string(),
            })
        })
        .collect()
}

pub fn format_corrections(rules: &[AsrCorrection]) -> String {
    rules
        .iter()
        .map(|r| format!("{} => {}", r.from, r.to))
        .collect::<Vec<_>>()
        .join("\n")
}

impl DeckApp {
    pub fn open_asr_corrections(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entity = cx.entity();
        let initial = format_corrections(&self.settings.asr.corrections);
        let textarea = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("复制没有问题 => 复测没有问题\nsofa deck => SofaDeck")
                .default_value(initial)
        });

        window.open_dialog(cx, move |dialog, _, _| {
            let textarea = textarea.clone();
            let textarea_ok = textarea.clone();
            let entity = entity.clone();
            dialog
                .title("识别纠正规则")
                .width(px(560.))
                .content(move |content, _, cx| {
                    let theme = cx.theme();
                    content.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .w_full()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(
                                        "每行一条「识别结果 => 正确文本」。中文同时按拼音匹配所有同音词（如「复制」也能命中「付制」），也可直接写拼音（如 fu4ce => 复测，可省略声调）；英文不区分大小写。空行与 # 开头的行会被忽略。",
                                    ),
                            )
                            .child(
                                div()
                                    .debug_selector(|| "asr-corrections-input".into())
                                    .child(Textarea::new(&textarea).h(px(180.))),
                            ),
                    )
                })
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
                .on_ok(move |_, _, cx| {
                    let raw = textarea_ok.read(cx).value();
                    let rules = parse_corrections(&raw);
                    entity.update(cx, |this, cx| {
                        this.set_asr_corrections(rules, cx);
                    });
                    true
                })
        });
    }
}
