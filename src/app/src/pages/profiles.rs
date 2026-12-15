use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::{DialogAction, DialogButtonProps, DialogClose, DialogFooter};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, WindowExt};
use gpui_kit::*;
use sofadec_core::AppProfile;

use crate::app::{DeckApp, EditingScope};
use crate::pages::import_export::{self, TransferAction};

pub fn render(app: &mut DeckApp, cx: &mut Context<DeckApp>) -> impl IntoElement {
    let theme = cx.theme();
    let current_win = app.current_window.clone();

    let mut list = div().flex().flex_col().gap_3();
    if app.profiles.profiles.is_empty() {
        list = list.child(
            crate::ui::section_card(theme)
                .debug_selector(|| "profiles-empty-state".into())
                .text_sm()
                .text_color(theme.muted_foreground)
                .child("暂无应用布局。前台窗口切换到不同应用时，可自动套用不同的按键映射。"),
        );
    }

    for (ix, profile) in app.profiles.profiles.iter().enumerate() {
        let is_active = app.active_profile.as_deref() == Some(profile.name.as_str());
        let rules = format_rules(profile);
        let enabled = profile.enabled;

        let card = crate::ui::section_card(theme)
            .p_4()
            .debug_selector(move || format!("profile-card-{ix}"))
            .border_color(if is_active {
                theme.primary
            } else {
                theme.border
            })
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
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(profile.name.clone()),
                            )
                            .child(if is_active {
                                div()
                                    .px_2()
                                    .py_0p5()
                                    .rounded_full()
                                    .bg(theme.primary)
                                    .text_color(theme.primary_foreground)
                                    .text_xs()
                                    .child("当前生效")
                            } else {
                                div()
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(rules),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Switch::new(("profile-enabled", ix))
                            .checked(enabled)
                            .color(theme.success)
                            .on_click(cx.listener(move |this, checked: &bool, window, cx| {
                                if let Some(p) = this.profiles.profiles.get_mut(ix) {
                                    p.enabled = *checked;
                                }
                                this.commit(window, cx);
                            })),
                    )
                    .child(
                        Button::new(("edit-keys", ix))
                            .outline()
                            .compact()
                            .label("编辑按键")
                            .debug_selector(move || format!("edit-keys-{ix}"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.scope = EditingScope::Profile(ix);
                                this.tab = 1;
                                this.refresh_scope_select(window, cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new(("edit-rules", ix))
                            .ghost()
                            .compact()
                            .label("匹配规则")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                open_profile_dialog(this, Some(ix), false, window, cx);
                            })),
                    )
                    .child(
                        Button::new(("export-profile", ix))
                            .ghost()
                            .compact()
                            .label("导出")
                            .debug_selector(move || format!("export-profile-{ix}"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                import_export::start_transfer(
                                    this,
                                    TransferAction::ExportProfile(ix),
                                    window,
                                    cx,
                                );
                            })),
                    )
                    .child(
                        Button::new(("delete-profile", ix))
                            .ghost()
                            .compact()
                            .label("删除")
                            .debug_selector(move || format!("delete-profile-{ix}"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.profiles.profiles.remove(ix);
                                this.commit(window, cx);
                            })),
                    ),
            );
        list = list.child(card);
    }

    let current_label = current_win
        .as_ref()
        .map(|w| format!("当前前台窗口：{} · {} · {}", w.process, w.wm_class, w.title))
        .unwrap_or_else(|| "无法获取当前前台窗口（需要 X11 会话）".into());

    div()
        .p_6()
        .max_w(px(860.))
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_xl().font_weight(FontWeight::BOLD).child("按应用切换布局"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("import-profile")
                                .outline()
                                .label("导入布局…")
                                .debug_selector(|| "import-profile".into())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    import_export::start_transfer(
                                        this,
                                        TransferAction::ImportProfile,
                                        window,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("add-profile")
                                .primary()
                                .label("新增布局")
                                .debug_selector(|| "add-profile".into())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    open_profile_dialog(this, None, false, window, cx);
                                })),
                        ),
                ),
        )
        .child(
            crate::ui::section_card(theme)
                .p_3()
                .debug_selector(|| "profiles-current-window-bar".into())
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_sm().text_color(theme.muted_foreground).child(current_label))
                .child(
                    Button::new("add-current-window")
                        .outline()
                        .compact()
                        .label("用当前窗口新建")
                        .debug_selector(|| "add-current-window".into())
                        .on_click(cx.listener(|this, _, window, cx| {
                            open_profile_dialog(this, Some(usize::MAX), false, window, cx);
                        })),
                ),
        )
        .child(list)
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("匹配规则：进程名（/proc/<pid>/comm）或 WM_CLASS 忽略大小写精确匹配；多个条件满足其一即生效。未覆盖的按键自动继承全局默认。"),
        )
}

fn format_rules(profile: &AppProfile) -> String {
    let mut parts = Vec::new();
    if !profile.match_exe.is_empty() {
        parts.push(format!("进程: {}", profile.match_exe.join(", ")));
    }
    if !profile.match_wm_class.is_empty() {
        parts.push(format!("WM_CLASS: {}", profile.match_wm_class.join(", ")));
    }
    parts.join("  |  ")
}

pub(crate) fn open_profile_dialog(
    app: &mut DeckApp,
    index: Option<usize>,
    select_new: bool,
    window: &mut Window,
    cx: &mut Context<DeckApp>,
) {
    let existing = index.and_then(|i| app.profiles.profiles.get(i)).cloned();
    let prefill_current = index == Some(usize::MAX);
    let current = if prefill_current {
        app.last_external_window
            .clone()
            .or_else(|| app.current_window.clone())
    } else {
        None
    };

    let name = existing
        .as_ref()
        .map(|p| p.name.clone())
        .or_else(|| current.as_ref().map(|w| w.process.clone()))
        .unwrap_or_default();
    let exe = existing
        .as_ref()
        .map(|p| p.match_exe.join(","))
        .or_else(|| current.as_ref().map(|w| w.process.clone()))
        .unwrap_or_default();
    let wm_class = existing
        .as_ref()
        .map(|p| p.match_wm_class.join(","))
        .or_else(|| current.as_ref().map(|w| w.wm_class.clone()))
        .unwrap_or_default();

    let name_input = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("布局名称，例如：浏览器")
            .default_value(name)
    });
    let exe_input = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("进程名，逗号分隔")
            .default_value(exe)
    });
    let class_input = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("WM_CLASS，逗号分隔")
            .default_value(wm_class)
    });
    let entity = cx.entity();

    let edit_index = if prefill_current { None } else { index };

    window.open_dialog(cx, move |dialog, _, _| {
        let name_input = name_input.clone();
        let exe_input = exe_input.clone();
        let class_input = class_input.clone();
        let name_ok = name_input.clone();
        let exe_ok = exe_input.clone();
        let class_ok = class_input.clone();
        let existing = existing.clone();
        let entity = entity.clone();
        dialog
            .title(if edit_index.is_some() {
                "编辑布局匹配规则"
            } else {
                "新增应用布局"
            })
            .width(px(460.))
            .content(move |content, _, cx| {
                let theme = cx.theme();
                content.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .w_full()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child("布局名称"),
                                )
                                .child(Input::new(&name_input)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child("匹配进程名（/proc/comm，逗号分隔）"),
                                )
                                .child(Input::new(&exe_input)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child("匹配 WM_CLASS（逗号分隔）"),
                                )
                                .child(Input::new(&class_input)),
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
            .on_ok(move |_, window, cx| {
                let name = name_ok.read(cx).value().trim().to_string();
                let exes = split_list(&exe_ok.read(cx).value());
                let classes = split_list(&class_ok.read(cx).value());
                if name.is_empty() || (exes.is_empty() && classes.is_empty()) {
                    return false;
                }
                entity.update(cx, |this, cx| {
                    if let Some(ix) = edit_index {
                        if let Some(p) = this.profiles.profiles.get_mut(ix) {
                            p.name = name;
                            p.match_exe = exes;
                            p.match_wm_class = classes;
                        }
                    } else {
                        let id = format!(
                            "profile-{}",
                            std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_millis())
                                .unwrap_or(0)
                        );
                        this.profiles.profiles.push(AppProfile {
                            id,
                            name,
                            enabled: true,
                            match_exe: exes,
                            match_wm_class: classes,
                            overrides: existing
                                .as_ref()
                                .map(|p| p.overrides.clone())
                                .unwrap_or_default(),
                        });
                        if select_new {
                            this.scope = EditingScope::Profile(this.profiles.profiles.len() - 1);
                        }
                    }
                    this.commit(window, cx);
                });
                true
            })
    });
}

fn split_list(text: &str) -> Vec<String> {
    text.split([',', '，'])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}
