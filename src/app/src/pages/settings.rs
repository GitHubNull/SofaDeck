use gpui_kit::component::ActiveTheme;
use gpui_kit::component::button::Button;
use gpui_kit::component::switch::Switch;
use gpui_kit::*;

use crate::app::DeckApp;
use crate::pages::import_export;

pub fn render(app: &DeckApp, cx: &mut Context<DeckApp>) -> impl IntoElement {
    let theme = cx.theme();
    let rec_dir_path = app.recording_dir();
    let rec_dir = rec_dir_path.display().to_string();

    div()
        .p_6()
        .max_w(px(860.))
        .flex()
        .flex_col()
        .gap_5()
        .child(div().text_xl().font_weight(FontWeight::BOLD).child("通用设置"))
        .child(
            div()
                .p_5()
                .rounded_lg()
                .border_1()
                .border_color(theme.border)
                .bg(theme.secondary)
                .flex()
                .flex_col()
                .gap_4()
                .child(div().font_weight(FontWeight::SEMIBOLD).child("系统集成"))
                .child(setting_row(
                    "系统托盘",
                    "在系统托盘显示 SofaDeck 图标；可通过托盘菜单显示主窗口或退出。",
                    "switch-tray",
                    app.settings.tray.enabled,
                    cx.listener(|this, checked: &bool, _, cx| {
                        this.set_tray_enabled(*checked, cx);
                    }),
                    cx,
                ))
                .child(setting_row(
                    "关窗最小化到托盘",
                    "开启后点击窗口关闭按钮仅最小化到托盘；从托盘菜单“退出”才会完全退出。",
                    "switch-close-to-tray",
                    app.settings.tray.close_to_tray,
                    cx.listener(|this, checked: &bool, _, cx| {
                        this.set_close_to_tray(*checked, cx);
                    }),
                    cx,
                ))
                .child(setting_row(
                    "开机自启",
                    "登录桌面后自动以最小化状态启动 SofaDeck（写入 ~/.config/autostart/sofadec.desktop）。",
                    "switch-autolaunch",
                    app.settings.autolaunch.enabled,
                    cx.listener(|this, checked: &bool, _, cx| {
                        this.set_autolaunch_enabled(*checked, cx);
                    }),
                    cx,
                )),
        )
        .child(
            div()
                .p_5()
                .rounded_lg()
                .border_1()
                .border_color(theme.border)
                .bg(theme.secondary)
                .flex()
                .flex_col()
                .gap_4()
                .child(div().font_weight(FontWeight::SEMIBOLD).child("语音采集"))
                .child(setting_row(
                    "按住说话录音",
                    "开启后按住语音键即录制 16kHz 单声道 WAV 到本地目录；与语音键绑定的按键动作并行，互不影响。",
                    "switch-voice-capture",
                    app.settings.voice_capture.enabled,
                    cx.listener(|this, checked: &bool, _, cx| {
                        this.set_voice_capture_enabled(*checked, cx);
                    }),
                    cx,
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .flex_1()
                                .min_w_0()
                                .child(div().text_sm().child("录音保存目录"))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(rec_dir),
                                ),
                        )
                        .child(
                            Button::new("open-recordings-dir")
                                .outline()
                                .compact()
                                .label("打开录音目录")
                                .on_click(move |_, _, _| {
                                    let _ = std::fs::create_dir_all(&rec_dir_path);
                                    let _ = std::process::Command::new("xdg-open").arg(&rec_dir_path).spawn();
                                }),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!(
                            "单次最长录制 {} 秒，超出自动保存；音频仅在本地处理，不上传任何服务器。",
                            app.settings.voice_capture.max_duration_secs
                        )),
                ),
        )
        .child(import_export::render_card(app, cx))
}

fn setting_row(
    title: &'static str,
    desc: &'static str,
    id: &'static str,
    checked: bool,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
    cx: &Context<DeckApp>,
) -> impl IntoElement {
    let theme = cx.theme();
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
                .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(title))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(desc),
                ),
        )
        .child(
            div().debug_selector(move || format!("{id}-control")).child(
                Switch::new(id)
                    .accessibility_label(title)
                    .checked(checked)
                    .on_change(on_change),
            ),
        )
}
