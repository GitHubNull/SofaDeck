use gpui_kit::component::ActiveTheme;
use gpui_kit::component::button::Button;
use gpui_kit::*;

use crate::app::DeckApp;

pub fn render(app: &DeckApp, cx: &mut Context<DeckApp>) -> impl IntoElement {
    let theme = cx.theme();
    let config_dir = app
        .store
        .as_ref()
        .map(|s| s.root().display().to_string())
        .unwrap_or_default();

    div()
        .p_6()
        .max_w(px(720.))
        .flex()
        .flex_col()
        .gap_4()
        .child(div().text_xl().font_weight(FontWeight::BOLD).child("关于 SofaDeck"))
        .child(
            div()
                .p_5()
                .rounded_lg()
                .border_1()
                .border_color(theme.border)
                .bg(theme.secondary)
                .flex()
                .flex_col()
                .gap_3()
                .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(format!("SofaDeck v{}", env!("CARGO_PKG_VERSION"))))
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child("把蓝牙电视遥控器变成电脑的快捷键面板。使用 Rust + GPUI Kit 构建，功能参考 MoteDeck。"),
                )
                .child(div().text_sm().child("平台：Linux (X11) · 架构预留 Windows / macOS"))
                .child(div().text_sm().child("开源协议：MIT"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(div().text_sm().text_color(theme.muted_foreground).child(format!("配置目录: {config_dir}")))
                        .child(
                            Button::new("open-config-dir")
                                .outline()
                                .compact()
                                .label("打开配置目录")
                                .on_click(move |_, _, _| {
                                    if !config_dir.is_empty() {
                                        let _ = std::process::Command::new("xdg-open").arg(&config_dir).spawn();
                                    }
                                }),
                        ),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("使用文档见项目 doc/usage/；开发维护教程见 doc/dev/；AI 代理指引见 AGENTS.md 与 doc/ai/。"),
        )
}
