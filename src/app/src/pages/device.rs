use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{ActiveTheme, IconName, Sizable};
use gpui_kit::*;

use crate::app::DeckApp;

pub fn render(app: &DeckApp, cx: &mut Context<DeckApp>) -> impl IntoElement {
    let theme = cx.theme();
    let muted_foreground = theme.muted_foreground;

    let devices_view = if app.devices.is_empty() {
        div()
            .p_4()
            .rounded_lg()
            .border_1()
            .border_dashed()
            .border_color(theme.border)
            .bg(theme.muted.opacity(0.3))
            .flex()
            .flex_col()
            .gap_2()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("尚未检测到 Google Chromecast 遥控器"))
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("1. 确保遥控器有电，长按【返回 + 主页】键约 5 秒，直到指示灯闪烁进入配对模式。"),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("2. 在 Linux Mint 系统托盘的蓝牙设置（Blueman）中扫描并配对 \"Chromecast Remote\"。"),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("3. 配对成功后点击下方【重新扫描】；若提示权限不足，请执行 sudo bash script/install.sh 并重新登录。"),
            )
    } else {
        let mut list = div().flex().flex_col().gap_2();
        for device in &app.devices {
            let vid_pid = format!("{:04x}:{:04x}", device.vendor_id, device.product_id);
            list = list.child(
                div()
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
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
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(format!("{} ({vid_pid})", device.name)),
                            )
                            .child(div().text_xs().text_color(theme.muted_foreground).child(
                                format!("输入节点: {} · 已通过 EVIOCGRAB 独占", device.path),
                            )),
                    )
                    .child(
                        div()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(theme.green.opacity(0.15))
                            .text_color(theme.green)
                            .text_xs()
                            .child("已捕获"),
                    ),
            );
        }
        list
    };

    let mut errors_view = div().flex().flex_col().gap_2();
    for err in &app.errors {
        errors_view = errors_view.child(
            div()
                .p_3()
                .rounded_lg()
                .border_1()
                .border_color(theme.warning.opacity(0.5))
                .bg(theme.warning.opacity(0.1))
                .text_sm()
                .text_color(theme.warning)
                .child(format!("⚠ {err}")),
        );
    }

    div()
        .p_6()
        .max_w(px(860.))
        .flex()
        .flex_col()
        .gap_5()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::BOLD)
                        .child("设备连接"),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(Button::new("rescan").primary().label("重新扫描").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.reconnect();
                                cx.notify();
                            }),
                        ))
                        .child(
                            Button::new("reload-config")
                                .outline()
                                .label("重新加载配置")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.reload(window, cx);
                                })),
                        ),
                ),
        )
        .child(devices_view)
        .child(
            div()
                .p_4()
                .rounded_lg()
                .border_1()
                .border_color(theme.border)
                .bg(theme.secondary.opacity(0.5))
                .flex()
                .flex_col()
                .gap_2()
                .child(div().font_weight(FontWeight::SEMIBOLD).child("运行状态"))
                .child(status_row(
                    "配置目录",
                    app.store
                        .as_ref()
                        .map(|s| s.root().display().to_string())
                        .unwrap_or_default(),
                    cx,
                ))
                .child(status_row(
                    "前台窗口",
                    app.current_window
                        .as_ref()
                        .map(|w| format!("{} ({}) — {}", w.process, w.wm_class, w.title))
                        .unwrap_or_else(|| "未知".into()),
                    cx,
                ))
                .child(battery_row(app.battery_level, cx))
                .child(status_row(
                    "最近动作",
                    app.last_action.clone().unwrap_or_else(|| "暂无".into()),
                    cx,
                ))
                .child(status_row(
                    "录音状态",
                    if !app.settings.voice_capture.enabled {
                        "未启用（可在设置页开启）".into()
                    } else if app.recording_active {
                        "正在录音…".into()
                    } else {
                        "待机（按住语音键说话）".into()
                    },
                    cx,
                ))
                .child(recording_row(app, cx)),
        )
        .child(errors_view)
        .child(div().text_xs().text_color(muted_foreground).child(
            "提示：支持 X11 会话下的按键映射、手势与按应用布局；按住语音键录音请在“设置”页开启。",
        ))
        .child(div().hidden().child(IconName::Check))
}

fn status_row(label: &str, value: String, cx: &Context<DeckApp>) -> impl IntoElement {
    let theme = cx.theme();
    div()
        .flex()
        .gap_3()
        .text_sm()
        .child(
            div()
                .w(px(80.))
                .text_color(theme.muted_foreground)
                .child(label.to_string()),
        )
        .child(div().flex_1().child(value))
}

pub(crate) fn battery_row(level: Option<u8>, cx: &Context<DeckApp>) -> impl IntoElement {
    let theme = cx.theme();
    let value: AnyElement = match level {
        Some(pct) => {
            let low = pct <= 20;
            let color = if low { theme.red } else { theme.green };
            div()
                .debug_selector(|| "remote-battery-bar".into())
                .flex()
                .items_center()
                .gap_3()
                .child(
                    Progress::new("remote-battery-progress")
                        .with_size(gpui_kit::component::Size::Small)
                        .w(px(180.))
                        .value(f32::from(pct))
                        .color(color),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(if low { theme.red } else { theme.foreground })
                        .child(format!("{pct}%{}", if low { "（电量偏低）" } else { "" })),
                )
                .into_any_element()
        }
        None => div()
            .debug_selector(|| "remote-battery-unavailable".into())
            .text_color(theme.muted_foreground)
            .child("不可用（未连接或遥控器未上报电量）")
            .into_any_element(),
    };
    div()
        .flex()
        .gap_3()
        .text_sm()
        .child(
            div()
                .w(px(80.))
                .text_color(theme.muted_foreground)
                .child("遥控器电量"),
        )
        .child(div().flex_1().child(value))
}

fn recording_row(app: &DeckApp, cx: &mut Context<DeckApp>) -> impl IntoElement {
    let theme = cx.theme();
    let value: AnyElement = match &app.last_recording {
        Some(recording) => {
            let (color, hover_color) = if theme.is_dark() {
                (rgb(0x60a5fa), rgb(0x93c5fd))
            } else {
                (rgb(0x2563eb), rgb(0x1d4ed8))
            };
            div()
                .id("last-recording-link")
                .debug_selector(|| "last-recording-link".into())
                .cursor_pointer()
                .text_color(color)
                .hover(|s| s.text_color(hover_color).underline())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.open_last_recording();
                    cx.notify();
                }))
                .child(recording.to_string())
                .into_any_element()
        }
        None => div().child("暂无").into_any_element(),
    };
    div()
        .flex()
        .gap_3()
        .text_sm()
        .child(
            div()
                .w(px(80.))
                .text_color(theme.muted_foreground)
                .child("最近录音"),
        )
        .child(div().flex_1().child(value))
}
