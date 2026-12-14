use gpui_kit::component::ActiveTheme;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::switch::Switch;
use gpui_kit::*;
use sofadec_platform_linux::asr::model::{MODEL_SIZE_BYTES, ModelStatus, inspect_model};

use crate::app::DeckApp;

pub const LANGUAGES: &[(&str, &str)] = &[
    ("zh", "中文"),
    ("en", "英文"),
    ("ja", "日文"),
    ("ko", "韩文"),
    ("yue", "粤语"),
    ("auto", "自动"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AsrModelUiState {
    Missing,
    Incomplete,
    Ready {
        size_bytes: u64,
    },
    Downloading {
        file_name: &'static str,
        downloaded: u64,
        total: Option<u64>,
    },
    Failed(String),
}

impl AsrModelUiState {
    pub fn from_status(status: ModelStatus) -> Self {
        match status {
            ModelStatus::Missing => Self::Missing,
            ModelStatus::Incomplete => Self::Incomplete,
            ModelStatus::Ready { size_bytes } => Self::Ready { size_bytes },
        }
    }
}

pub fn render_card(app: &DeckApp, cx: &mut Context<DeckApp>) -> impl IntoElement {
    let theme = cx.theme().clone();
    let asr = &app.settings.asr;

    let mut lang_row = div().flex().flex_wrap().items_center().gap_1().child(
        div()
            .text_sm()
            .text_color(theme.muted_foreground)
            .child("识别语言："),
    );
    for &(code, label) in LANGUAGES {
        let selected = asr.language == code;
        let btn = Button::new(format!("asr-lang-btn-{code}"))
            .compact()
            .label(label)
            .accessibility_label(format!("识别语言 {label}"));
        let btn = if selected { btn.primary() } else { btn.ghost() };
        lang_row = lang_row.child(
            div()
                .debug_selector(move || format!("asr-lang-{code}"))
                .child(btn.on_click(cx.listener(move |this, _, _, cx| {
                    this.set_asr_language(code, cx);
                }))),
        );
    }

    let mut thread_row = div().flex().items_center().gap_1().child(
        div()
            .text_sm()
            .text_color(theme.muted_foreground)
            .child("线程数："),
    );
    for threads in [1u32, 2, 4] {
        let selected = asr.num_threads == threads;
        let btn = Button::new(format!("asr-threads-btn-{threads}"))
            .compact()
            .label(threads.to_string());
        let btn = if selected { btn.primary() } else { btn.ghost() };
        thread_row = thread_row.child(
            div()
                .debug_selector(move || format!("asr-threads-{threads}"))
                .child(btn.on_click(cx.listener(move |this, _, _, cx| {
                    this.set_asr_num_threads(threads, cx);
                }))),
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
        .child(div().font_weight(FontWeight::SEMIBOLD).child("本地语音识别（SenseVoice）"))
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("完全离线识别，不联网、无需密钥。将语音槽位出口切到「语音识别」后，说话内容会直接输入到当前聚焦窗口。"),
        )
        .child(render_model_row(app, cx))
        .child(lang_row)
        .child(thread_row)
        .child(toggle_row(
            "逆文本正则化（ITN）",
            "将「一百二十三」等口头数字转换为「123」、标点智能格式化。",
            "switch-asr-itn",
            asr.use_itn,
            cx.listener(|this, checked: &bool, _, cx| this.set_asr_use_itn(*checked, cx)),
            cx,
        ))
        .child(toggle_row(
            "识别后自动上屏",
            "识别完成后通过 X11 Unicode 键码直接键入前台窗口（不占用剪贴板）；关闭时仅弹出识别文字。",
            "switch-asr-inject",
            asr.inject_text,
            cx.listener(|this, checked: &bool, _, cx| this.set_asr_inject_text(*checked, cx)),
            cx,
        ))
        .child(crate::pages::asr_corrections::render_row(app, cx))
        .child(
            div()
                .debug_selector(|| "asr-last-text".into())
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(match &app.last_asr_text {
                    Some(text) => format!("最近识别：{text}"),
                    None => "最近识别：（暂无）".to_string(),
                }),
        )
}

fn render_model_row(app: &DeckApp, cx: &mut Context<DeckApp>) -> impl IntoElement {
    let theme = cx.theme();
    let dir = app
        .settings
        .asr
        .model_dir
        .clone()
        .unwrap_or_else(sofadec_platform_linux::asr::model::default_model_dir);
    let (status_text, is_error) = match &app.asr_model_state {
        AsrModelUiState::Missing => (
            format!(
                "未安装（约 {:.0} MB）· {}",
                MODEL_SIZE_BYTES as f64 / 1_048_576.0,
                dir.display()
            ),
            false,
        ),
        AsrModelUiState::Incomplete => (
            format!("模型文件不完整，请重新下载 · {}", dir.display()),
            true,
        ),
        AsrModelUiState::Ready { size_bytes } => (
            format!(
                "已安装（{:.1} MB）· {}",
                *size_bytes as f64 / 1_048_576.0,
                dir.display()
            ),
            false,
        ),
        AsrModelUiState::Downloading {
            file_name,
            downloaded,
            total,
        } => {
            let pct = total
                .filter(|t| *t > 0)
                .map(|t| format!("{}%", downloaded.saturating_mul(100) / t))
                .unwrap_or_else(|| "…".into());
            (
                format!(
                    "正在下载 {file_name}：{pct}（{:.1} MB）",
                    *downloaded as f64 / 1_048_576.0
                ),
                false,
            )
        }
        AsrModelUiState::Failed(err) => (format!("下载失败：{err}"), true),
    };

    let ready = matches!(app.asr_model_state, AsrModelUiState::Ready { .. });
    let downloading = matches!(app.asr_model_state, AsrModelUiState::Downloading { .. });
    let mut actions = div().flex().items_center().gap_2();
    if downloading {
        actions = actions.child(
            div().debug_selector(|| "asr-model-cancel".into()).child(
                Button::new("asr-model-cancel-btn")
                    .outline()
                    .compact()
                    .label("取消")
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_asr_model_download(cx))),
            ),
        );
    } else {
        actions = actions.child(
            div().debug_selector(|| "asr-model-download".into()).child(
                Button::new("asr-model-download-btn")
                    .primary()
                    .compact()
                    .label(if ready {
                        "重新校验"
                    } else {
                        "下载模型"
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.start_asr_model_download(cx))),
            ),
        );
        if ready {
            actions = actions.child(
                div().debug_selector(|| "asr-model-remove".into()).child(
                    Button::new("asr-model-remove-btn")
                        .ghost()
                        .compact()
                        .label("删除模型")
                        .on_click(cx.listener(|this, _, _, cx| this.remove_asr_model(cx))),
                ),
            );
        }
    }

    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_xs()
                .text_color(if is_error {
                    theme.red
                } else {
                    theme.muted_foreground
                })
                .child(status_text),
        )
        .child(actions)
}

fn toggle_row(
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

#[doc(hidden)]
pub fn refresh_model_state(app: &DeckApp) -> AsrModelUiState {
    AsrModelUiState::from_status(inspect_model(app.settings.asr.model_dir.as_deref()))
}
