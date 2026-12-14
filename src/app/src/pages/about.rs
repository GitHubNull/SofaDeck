use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Sizable, Size};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::app::DeckApp;
use crate::update::UpdateUiState;

pub fn render(app: &DeckApp, cx: &mut Context<DeckApp>) -> impl IntoElement {
    let theme = cx.theme();
    let border = theme.border;
    let secondary = theme.secondary;
    let muted_foreground = theme.muted_foreground;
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
                .border_color(border)
                .bg(secondary)
                .flex()
                .flex_col()
                .gap_3()
                .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(format!("SofaDeck v{}", env!("CARGO_PKG_VERSION"))))
                .child(
                    div()
                        .text_sm()
                        .text_color(muted_foreground)
                        .child("把蓝牙电视遥控器变成电脑的快捷键面板。使用 Rust + GPUI Kit 构建，功能参考 MoteDeck。"),
                )
                .child(div().text_sm().child("平台：Linux (X11) · 架构预留 Windows / macOS"))
                .child(div().text_sm().child("开源协议：MIT"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(div().text_sm().text_color(muted_foreground).child(format!("配置目录: {config_dir}")))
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
        .child(update_card(app, cx))
        .child(
            div()
                .text_xs()
                .text_color(muted_foreground)
                .child("使用文档见项目 doc/usage/；开发维护教程见 doc/dev/；AI 代理指引见 AGENTS.md 与 doc/ai/。"),
        )
}

fn update_card(app: &DeckApp, cx: &mut Context<DeckApp>) -> impl IntoElement {
    let theme = cx.theme();
    let border = theme.border;
    let secondary = theme.secondary;
    let muted_foreground = theme.muted_foreground;
    let busy = app.update_state.is_busy();
    let checking = matches!(app.update_state, UpdateUiState::Checking);

    div()
        .p_5()
        .rounded_lg()
        .border_1()
        .border_color(border)
        .bg(secondary)
        .flex()
        .flex_col()
        .gap_3()
        .child(div().font_weight(FontWeight::SEMIBOLD).child("检查更新"))
        .child(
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
                        .child(div().text_sm().child("自动检查更新"))
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_foreground)
                                .child("每天启动后检查一次 GitHub Releases，发现新版本仅提示，不会自动替换程序。"),
                        ),
                )
                .child(
                    div()
                        .debug_selector(|| "switch-update-auto-check-control".into())
                        .child(
                            Switch::new("switch-update-auto-check")
                                .accessibility_label("自动检查更新")
                                .checked(app.settings.update.auto_check)
                                .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                    this.set_update_auto_check(*checked, cx);
                                })),
                        ),
                ),
        )
        .child(update_status_view(app, cx))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .when(!busy, |this| {
                    this.child(
                        div().debug_selector(|| "update-check-now".into()).child(
                            Button::new("update-check-now-btn")
                                .outline()
                                .compact()
                                .label(if matches!(app.update_state, UpdateUiState::Failed(_)) {
                                    "重试检查"
                                } else {
                                    "立即检查"
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.check_for_updates(cx);
                                })),
                        ),
                    )
                })
                .when(checking, |this| {
                    this.child(
                        div()
                            .debug_selector(|| "update-checking".into())
                            .text_sm()
                            .text_color(muted_foreground)
                            .child("正在检查 GitHub Releases…"),
                    )
                }),
        )
}

fn update_status_view(app: &DeckApp, cx: &mut Context<DeckApp>) -> AnyElement {
    let theme = cx.theme();
    match &app.update_state {
        UpdateUiState::Idle => div()
            .text_sm()
            .text_color(theme.muted_foreground)
            .child("尚未检查更新")
            .into_any_element(),
        UpdateUiState::Checking => Progress::new("update-check-progress")
            .with_size(Size::Small)
            .loading(true)
            .into_any_element(),
        UpdateUiState::UpToDate => div()
            .debug_selector(|| "update-up-to-date".into())
            .text_sm()
            .text_color(theme.green)
            .child("✓ 当前已是最新版本")
            .into_any_element(),
        UpdateUiState::Available(release) => {
            let notes = release.notes.trim();
            div()
                .debug_selector(|| "update-available".into())
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.green)
                        .child(format!("发现新版本 {}", release.tag)),
                )
                .when(!notes.is_empty(), |this| {
                    this.child(
                        div()
                            .p_3()
                            .rounded_md()
                            .bg(theme.muted.opacity(0.25))
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .max_h(px(120.))
                            .overflow_hidden()
                            .child(notes.to_string()),
                    )
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div().debug_selector(|| "update-download".into()).child(
                                Button::new("update-download-btn")
                                    .primary()
                                    .compact()
                                    .label("下载更新包（校验 SHA-256）")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.download_available_update(cx);
                                    })),
                            ),
                        )
                        .child(
                            div().debug_selector(|| "update-open-page".into()).child(
                                Button::new("update-open-page-btn")
                                    .outline()
                                    .compact()
                                    .label("打开发布页")
                                    .on_click({
                                        let url = release.url.clone();
                                        cx.listener(move |this, _, _, _| {
                                            this.open_update_release_page(&url);
                                        })
                                    }),
                            ),
                        ),
                )
                .into_any_element()
        }
        UpdateUiState::Downloading {
            downloaded, total, ..
        } => {
            let pct = total
                .filter(|t| *t > 0)
                .map(|t| (*downloaded as f64 * 100.0 / t as f64) as f32);
            let label = match (downloaded, total) {
                (done, Some(t)) if *t > 0 => {
                    format!(
                        "正在下载… {:.1} / {:.1} MB",
                        *done as f64 / 1e6,
                        *t as f64 / 1e6
                    )
                }
                (done, _) => format!("正在下载… {:.1} MB", *done as f64 / 1e6),
            };
            div()
                .debug_selector(|| "update-downloading".into())
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    Progress::new("update-download-progress")
                        .with_size(Size::Small)
                        .value(pct.unwrap_or(0.0))
                        .loading(pct.is_none()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(label),
                        )
                        .child(
                            div()
                                .debug_selector(|| "update-cancel-download".into())
                                .child(
                                    Button::new("update-cancel-download-btn")
                                        .outline()
                                        .compact()
                                        .label("取消")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.cancel_update_download();
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
                .into_any_element()
        }
        UpdateUiState::Downloaded { release, path } => div()
            .debug_selector(|| "update-downloaded".into())
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_sm()
                    .text_color(theme.green)
                    .child(format!("{} 更新包已下载并通过 SHA-256 校验：", release.tag)),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(path.display().to_string()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .debug_selector(|| "update-open-downloaded".into())
                            .child(
                                Button::new("update-open-downloaded-btn")
                                    .outline()
                                    .compact()
                                    .label("打开所在目录")
                                    .on_click(cx.listener(|this, _, _, _| {
                                        this.open_downloaded_update();
                                    })),
                            ),
                    )
                    .child(
                        div().debug_selector(|| "update-open-page".into()).child(
                            Button::new("update-open-page-btn")
                                .outline()
                                .compact()
                                .label("查看安装说明")
                                .on_click({
                                    let url = release.url.clone();
                                    cx.listener(move |this, _, _, _| {
                                        this.open_update_release_page(&url);
                                    })
                                }),
                        ),
                    ),
            )
            .into_any_element(),
        UpdateUiState::Failed(msg) => div()
            .debug_selector(|| "update-failed".into())
            .text_sm()
            .text_color(theme.warning)
            .child(format!("⚠ {msg}"))
            .into_any_element(),
    }
}
