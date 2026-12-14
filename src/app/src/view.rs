use gpui_kit::component::{ActiveTheme, WindowExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::app::DeckApp;
use crate::pages;

impl DeckApp {
    fn render_title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.entity().downgrade();
        component::TitleBar::new()
            .on_close_window(move |_, window, cx| {
                let should_close = weak
                    .update(cx, |this, cx| this.handle_close_request(window, cx))
                    .unwrap_or(true);
                if should_close {
                    window.remove_window();
                }
            })
            .child(
                div()
                    .debug_selector(|| "titlebar-app-title".into())
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .child("SofaDeck"),
            )
    }

    fn render_device_status(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let connected = !self.devices.is_empty();
        let color = if connected { theme.green } else { theme.yellow };
        let status = if !self.engine.is_some() {
            "引擎未运行"
        } else if connected {
            "遥控器已连接（独占捕获中）"
        } else {
            "等待遥控器连接"
        };
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().w(px(8.)).h(px(8.)).rounded_full().bg(color))
            .child(div().text_sm().child(status))
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!(
                        "当前布局: {}",
                        self.active_profile.as_deref().unwrap_or("全局默认")
                    )),
            )
            .when_some(self.battery_level, |this, pct| {
                this.child(
                    div()
                        .debug_selector(|| "header-battery".into())
                        .px_2()
                        .py(px(2.))
                        .rounded_md()
                        .text_xs()
                        .bg(if pct <= 20 {
                            theme.red.opacity(0.15)
                        } else {
                            theme.green.opacity(0.15)
                        })
                        .text_color(if pct <= 20 { theme.red } else { theme.green })
                        .child(format!("电量 {pct}%")),
                )
            })
    }

    fn render_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.tab {
            0 => pages::device::render(self, cx).into_any_element(),
            1 => pages::buttons::render(self, window, cx).into_any_element(),
            2 => pages::profiles::render(self, cx).into_any_element(),
            3 => pages::settings::render(self, cx).into_any_element(),
            _ => pages::about::render(self, cx).into_any_element(),
        }
    }
}

impl Render for DeckApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(msg) = self.pending_toast.take() {
            window.push_notification(
                gpui_kit::component::notification::Notification::new()
                    .message(msg)
                    .with_type(gpui_kit::component::notification::NotificationType::Info)
                    .placement(gpui_kit::Anchor::BottomRight),
                cx,
            );
        }
        let theme = cx.theme().clone();
        let content = self.render_page(window, cx);
        let theme_colors = theme.colors;
        let is_client_decorated = matches!(window.window_decorations(), Decorations::Client { .. });

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme_colors.background)
            .text_color(theme_colors.foreground)
            .when(is_client_decorated, |this| {
                this.child(self.render_title_bar(cx))
            })
            .child(
                div()
                    .px_4()
                    .py_2()
                    .border_b_1()
                    .border_color(theme_colors.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        component::tab::TabBar::new("main-tabs")
                            .underline()
                            .selected_index(self.tab)
                            .children([
                                component::tab::Tab::new()
                                    .label("设备")
                                    .debug_selector(|| "tab-device".into()),
                                component::tab::Tab::new()
                                    .label("按键映射")
                                    .debug_selector(|| "tab-buttons".into()),
                                component::tab::Tab::new()
                                    .label("应用布局")
                                    .debug_selector(|| "tab-profiles".into()),
                                component::tab::Tab::new()
                                    .label("设置")
                                    .debug_selector(|| "tab-settings".into()),
                                component::tab::Tab::new()
                                    .label("关于")
                                    .debug_selector(|| "tab-about".into()),
                            ])
                            .on_click(cx.listener(|this, ix: &usize, _, cx| {
                                this.tab = *ix;
                                cx.notify();
                            })),
                    )
                    .child(self.render_device_status(cx)),
            )
            .child(
                div().flex_1().overflow_hidden().child(
                    div()
                        .id("page-scroll")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .child(content),
                ),
            )
    }
}
