use std::path::{Path, PathBuf};

use gpui_kit::component::ActiveTheme;
use gpui_kit::component::WindowExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::{DialogAction, DialogButtonProps, DialogClose, DialogFooter};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::notification::{Notification, NotificationType};
use gpui_kit::*;

use sofadec_core::{ConfigStore, ImportOutcome};

use crate::app::DeckApp;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferAction {
    ExportBundle,
    ImportBundle,
    ExportProfile(usize),
    ImportProfile,
}

pub fn render_card(app: &DeckApp, cx: &mut Context<DeckApp>) -> impl IntoElement {
    let theme = cx.theme();
    let status = app.import_export_status.clone();

    div()
        .p_5()
        .rounded_lg()
        .border_1()
        .border_color(theme.border)
        .bg(theme.secondary)
        .flex()
        .flex_col()
        .gap_4()
        .child(div().font_weight(FontWeight::SEMIBOLD).child("配置备份与恢复"))
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("导出完整配置（全局按键、应用布局、键码覆盖、通用设置）为 YAML 文件；导入前会自动备份当前配置到配置目录的 backups/ 下。"),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    Button::new("export-bundle")
                        .outline()
                        .compact()
                        .label("导出完整配置…")
                        .debug_selector(|| "export-bundle".into())
                        .on_click(cx.listener(|this, _, window, cx| {
                            start_transfer(this, TransferAction::ExportBundle, window, cx);
                        })),
                )
                .child(
                    Button::new("import-bundle")
                        .outline()
                        .compact()
                        .label("导入完整配置…")
                        .debug_selector(|| "import-bundle".into())
                        .on_click(cx.listener(|this, _, window, cx| {
                            start_transfer(this, TransferAction::ImportBundle, window, cx);
                        })),
                ),
        )
        .child(match status {
            Some(msg) => div()
                .debug_selector(|| "import-export-status".into())
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(msg),
            None => div(),
        })
}

pub fn start_transfer(
    app: &mut DeckApp,
    action: TransferAction,
    window: &mut Window,
    cx: &mut Context<DeckApp>,
) {
    let Some(store) = app.store.clone() else {
        app.import_export_status = Some("配置目录不可用".into());
        cx.notify();
        return;
    };
    let suggested = match action {
        TransferAction::ExportBundle => "sofadec-config.yaml".to_string(),
        TransferAction::ExportProfile(ix) => app
            .profiles
            .profiles
            .get(ix)
            .map(|p| format!("sofadec-profile-{}.yaml", sanitize_filename(&p.id)))
            .unwrap_or_else(|| "sofadec-profile.yaml".into()),
        _ => String::new(),
    };
    let initial_dir = default_export_dir();
    let window_handle = window.window_handle();

    cx.spawn(async move |this, cx| {
        if matches!(
            action,
            TransferAction::ExportBundle | TransferAction::ExportProfile(_)
        ) {
            let rx = cx.update(|cx| cx.prompt_for_new_path(&initial_dir, Some(&suggested)));
            match rx.await {
                Ok(Ok(Some(path))) => {
                    let _ = cx.update_window(window_handle, |_, window, cx| {
                        let _ = this.update(cx, |this, cx| {
                            perform_export(&store, action, &path, this, window, cx)
                        });
                    });
                }
                Ok(Ok(None)) => {}
                Ok(Err(err)) => {
                    let _ = cx.update_window(window_handle, |_, window, cx| {
                        let _ = this.update(cx, |this, cx| {
                            this.import_export_status =
                                Some(format!("系统保存对话框不可用（{err}），请手动输入路径"));
                            open_path_dialog(this, action, &initial_dir, window, cx);
                        });
                    });
                }
                Err(_) => {}
            }
        } else {
            let options = PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some("选择 SofaDeck YAML 配置文件".into()),
            };
            let rx = cx.update(|cx| cx.prompt_for_paths(options));
            match rx.await {
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.into_iter().next() {
                        let _ = cx.update_window(window_handle, |_, window, cx| {
                            let _ = this.update(cx, |_, cx| {
                                confirm_import(&store, action, &path, window, cx)
                            });
                        });
                    }
                }
                Ok(Ok(None)) => {}
                Ok(Err(err)) => {
                    let _ = cx.update_window(window_handle, |_, window, cx| {
                        let _ = this.update(cx, |this, cx| {
                            this.import_export_status =
                                Some(format!("系统打开对话框不可用（{err}），请手动输入路径"));
                            open_path_dialog(this, action, &initial_dir, window, cx);
                        });
                    });
                }
                Err(_) => {}
            }
        }
    })
    .detach();
}

fn confirm_import(
    store: &ConfigStore,
    action: TransferAction,
    path: &Path,
    window: &mut Window,
    cx: &mut Context<DeckApp>,
) {
    let store = store.clone();
    let path = path.to_path_buf();
    let entity = cx.entity();
    let description = match action {
        TransferAction::ImportBundle => {
            "导入将覆盖全局按键映射、全部应用布局、键码覆盖和通用设置，并立即重载引擎。当前配置会先备份到 backups/ 目录。"
        }
        _ => {
            "导入将新增或按 id 替换同名应用布局，并立即重载引擎。当前配置会先备份到 backups/ 目录。"
        }
    };

    window.open_dialog(cx, move |dialog, _, _| {
        let store = store.clone();
        let path = path.clone();
        let display_path = path.clone();
        let entity = entity.clone();
        dialog
            .title("确认导入配置？")
            .width(px(460.))
            .content(move |content, _, cx| {
                let theme = cx.theme();
                content.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().text_sm().child(description))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(format!("来源文件：{}", display_path.display())),
                        ),
                )
            })
            .button_props(
                DialogButtonProps::default()
                    .ok_text("备份并导入")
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
                                .label("备份并导入")
                                .debug_selector(|| "dialog-ok".into()),
                        ),
                    ),
            )
            .on_ok(move |_, window, cx| {
                entity.update(cx, |this, cx| {
                    perform_import(&store, action, &path, this, window, cx);
                });
                true
            })
    });
}

fn open_path_dialog(
    app: &mut DeckApp,
    action: TransferAction,
    initial_dir: &Path,
    window: &mut Window,
    cx: &mut Context<DeckApp>,
) {
    let Some(store) = app.store.clone() else {
        return;
    };
    let entity = cx.entity();
    let default_path = match action {
        TransferAction::ExportBundle => initial_dir.join("sofadec-config.yaml"),
        TransferAction::ExportProfile(ix) => {
            let name = app
                .profiles
                .profiles
                .get(ix)
                .map(|p| sanitize_filename(&p.id))
                .unwrap_or_else(|| "profile".into());
            initial_dir.join(format!("sofadec-profile-{name}.yaml"))
        }
        _ => initial_dir.to_path_buf(),
    };
    let input = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("YAML 文件路径，例如 /home/user/Desktop/sofadec.yaml")
            .default_value(default_path.display().to_string())
    });
    let is_export = matches!(
        action,
        TransferAction::ExportBundle | TransferAction::ExportProfile(_)
    );

    window.open_dialog(cx, move |dialog, _, _| {
        let input = input.clone();
        let input_ok = input.clone();
        let store = store.clone();
        let entity = entity.clone();
        dialog
            .title(if is_export {
                "输入导出文件路径"
            } else {
                "输入导入文件路径"
            })
            .width(px(480.))
            .content(move |content, _, _| content.child(Input::new(&input)))
            .button_props(
                DialogButtonProps::default()
                    .ok_text("确定")
                    .cancel_text("取消")
                    .show_cancel(true),
            )
            .footer(
                DialogFooter::new()
                    .child(DialogClose::new().trigger(|button| button.outline().label("取消")))
                    .child(
                        DialogAction::new().child(
                            Button::new("ok")
                                .primary()
                                .label("确定")
                                .debug_selector(|| "dialog-ok".into()),
                        ),
                    ),
            )
            .on_ok(move |_, window, cx| {
                let raw = input_ok.read(cx).value().trim().to_string();
                if raw.is_empty() {
                    return false;
                }
                let path = PathBuf::from(raw);
                if is_export {
                    entity.update(cx, |this, cx| {
                        perform_export(&store, action, &path, this, window, cx);
                    });
                    true
                } else {
                    entity.update(cx, |_, cx| {
                        confirm_import(&store, action, &path, window, cx);
                    });
                    false
                }
            })
    });
}

fn perform_export(
    store: &ConfigStore,
    action: TransferAction,
    path: &Path,
    app: &mut DeckApp,
    window: &mut Window,
    cx: &mut Context<DeckApp>,
) {
    let result = match action {
        TransferAction::ExportBundle => store.export_bundle(path),
        TransferAction::ExportProfile(ix) => match app.profiles.profiles.get(ix) {
            Some(profile) => store.export_profile(&profile.id, path),
            None => return,
        },
        _ => return,
    };
    match result {
        Ok(()) => {
            let msg = format!("已导出到 {}", path.display());
            notify(window, cx, true, msg.clone());
            app.import_export_status = Some(msg);
        }
        Err(err) => {
            let msg = format!("导出失败: {err}");
            notify(window, cx, false, msg.clone());
            app.import_export_status = Some(msg);
        }
    }
    cx.notify();
}

fn perform_import(
    store: &ConfigStore,
    action: TransferAction,
    path: &Path,
    app: &mut DeckApp,
    window: &mut Window,
    cx: &mut Context<DeckApp>,
) {
    let result = match action {
        TransferAction::ImportBundle => store.import_bundle(path),
        TransferAction::ImportProfile => store.import_profile(path),
        _ => return,
    };
    match result {
        Ok(outcome) => {
            let msg = format_outcome(action, &outcome);
            notify(window, cx, true, msg.clone());
            app.import_export_status = Some(msg);
            app.reload(window, cx);
        }
        Err(err) => {
            let msg = format!("导入失败: {err}");
            notify(window, cx, false, msg.clone());
            app.import_export_status = Some(msg);
            cx.notify();
        }
    }
}

fn format_outcome(action: TransferAction, outcome: &ImportOutcome) -> String {
    let what = match action {
        TransferAction::ImportBundle => "完整配置".to_string(),
        _ => format!(
            "应用布局「{}」",
            outcome.imported_profile.as_deref().unwrap_or("未知")
        ),
    };
    match &outcome.backup_dir {
        Some(dir) => format!("已导入{what}，原配置备份于 {}", dir.display()),
        None => format!("已导入{what}"),
    }
}

fn notify(window: &mut Window, cx: &mut App, ok: bool, msg: String) {
    let kind = if ok {
        NotificationType::Success
    } else {
        NotificationType::Error
    };
    window.push_notification(
        Notification::new()
            .message(msg)
            .with_type(kind)
            .placement(gpui_kit::Anchor::BottomRight),
        cx,
    );
}

fn sanitize_filename(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn default_export_dir() -> PathBuf {
    directories::UserDirs::new()
        .and_then(|dirs| {
            dirs.desktop_dir()
                .map(Path::to_path_buf)
                .or_else(|| Some(dirs.home_dir().to_path_buf()))
        })
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}
