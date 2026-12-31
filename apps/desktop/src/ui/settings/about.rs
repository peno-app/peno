//! App identity, installed build and live update state.

use super::*;
use crate::state::{InstallAccess, UpdatePhase};
use nsh_base::text_view::{MarkdownOptions, TextViewLinks};

pub(super) fn about_tab(store: Store) -> impl IntoElement {
    let (version, build) = app_version(store);
    view()
        .w_full()
        .pt(px(69.0))
        .items_center()
        .child(
            image(asset!("logo.png"))
                .test_id("about-logo")
                .size(px(92.0)),
        )
        .child(
            text("Peno")
                .mt(px(23.0))
                .text_size(px(32.0))
                .line_height(px(40.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
        )
        .child(version.map(move |version| {
            text(move || {
                let version = format!("{} {version}", tr("Version", "版本"));
                match build {
                    Some(build) => format!("{version}  ·  {} {build}", tr("Build", "构建")),
                    None => version,
                }
            })
            .test_id("about-version")
            .mt(px(14.0))
            .text_sm()
            .line_height(px(20.0))
            .text_color(move || theme().muted_foreground)
            .select_text()
        }))
        .child(view().w_full().mt(px(62.0)).child(updates_card(store)))
}

pub(in crate::ui) fn app_version(store: Store) -> (Option<String>, Option<u64>) {
    let manifest = serde_json::from_str::<serde_json::Value>(include_str!("../../../nsh.json"))
        .unwrap_or_default();
    let version = store
        .current_version()
        .or_else(|| manifest["version"].as_str().map(str::to_owned));
    let build = nsh_core::element::app_info()
        .and_then(|info| info.build)
        .or_else(|| manifest["build"].as_u64());
    (version, build)
}

fn progress_percent(phase: &UpdatePhase) -> Option<f32> {
    match phase {
        UpdatePhase::Downloading {
            received,
            total: Some(total),
        } if *total > 0 => Some((*received as f32 / *total as f32 * 100.0).min(100.0)),
        _ => None,
    }
}

fn updates_card(store: Store) -> impl IntoElement {
    let phase = store.update_phase_signal();
    let info = store.update_info_signal();
    let can_install = move || store.update_access().is_writable();
    let disabled = move || {
        phase.with(UpdatePhase::is_busy)
            || matches!(phase.get(), UpdatePhase::Unsupported)
            || matches!(phase.get(), UpdatePhase::Available)
                && (!can_install() || store.has_running_sessions())
    };
    let action = move || match phase.get() {
        UpdatePhase::Available => tr("Update and restart", "更新并重启"),
        UpdatePhase::Failed(_) => tr("Try again", "重试"),
        UpdatePhase::UpToDate => tr("Check again", "再次检查"),
        UpdatePhase::Checking => tr("Checking…", "检查中…"),
        UpdatePhase::Downloading { .. } => phase
            .with(progress_percent)
            .map(|value| format!("{value:.0}%"))
            .unwrap_or_else(|| tr("Downloading…", "下载中…")),
        UpdatePhase::Installing | UpdatePhase::Restarting => tr("Updating…", "更新中…"),
        UpdatePhase::Unsupported | UpdatePhase::Idle => tr("Check now", "立即检查"),
    };
    let status = move || match phase.get() {
        UpdatePhase::Unsupported => tr(
            "Update checks are available in packaged builds.",
            "正式打包版本支持检查更新。",
        ),
        UpdatePhase::Idle => tr(
            "Check GitHub Releases for a newer version.",
            "从 GitHub Releases 检查新版本。",
        ),
        UpdatePhase::Checking => tr("Checking for updates…", "正在检查更新…"),
        UpdatePhase::UpToDate => tr("You're up to date.", "已是最新版本。"),
        UpdatePhase::Available => match info.get() {
            Some(update) => tr(
                "Version {version} is available.",
                "有新版本 {version} 可用。",
            )
            .replace("{version}", &update.version),
            None => tr("A new version is available.", "有新版本可用。"),
        },
        UpdatePhase::Downloading { .. } => match info.get() {
            Some(update) => tr("Downloading version {version}…", "正在下载版本 {version}…")
                .replace("{version}", &update.version),
            None => tr("Downloading update…", "正在下载更新…"),
        },
        UpdatePhase::Installing => tr("Installing update…", "正在安装更新…"),
        UpdatePhase::Restarting => tr("Restarting to finish the update…", "正在重启以完成更新…"),
        UpdatePhase::Failed(error) => format!("{}: {error}", tr("Update failed", "更新失败")),
    };
    settings_card(
        view()
            .w_full()
            .min_h(px(138.0))
            .p(px(19.0))
            .gap_3()
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(
                        view()
                            .flex_1()
                            .child(section_title("Software update", "软件更新")),
                    )
                    .child(
                        view().min_w(px(174.0)).child(
                            Button::new(action)
                                .test_id("update-action")
                                .tone_fn(move || match phase.get() {
                                    UpdatePhase::Available => ButtonTone::Primary,
                                    UpdatePhase::Unsupported
                                    | UpdatePhase::Checking
                                    | UpdatePhase::Downloading { .. }
                                    | UpdatePhase::Installing
                                    | UpdatePhase::Restarting => ButtonTone::Secondary,
                                    _ => ButtonTone::Outline,
                                })
                                .disabled(disabled)
                                .accessibility_label(move || match phase.get() {
                                    UpdatePhase::Unsupported | UpdatePhase::Idle => {
                                        tr("Check for Updates", "检查更新")
                                    }
                                    _ => action(),
                                })
                                .on_press(move || match phase.get() {
                                    UpdatePhase::Available => store.install_update(),
                                    UpdatePhase::Unsupported => {}
                                    _ => store.check_for_updates(),
                                })
                                .into_element(),
                        ),
                    ),
            )
            .child(
                text(status)
                    .test_id("update-status")
                    .text_sm()
                    .line_height(px(21.0))
                    .text_color(move || {
                        if matches!(phase.get(), UpdatePhase::Failed(_)) {
                            theme().destructive
                        } else {
                            theme().muted_foreground
                        }
                    }),
            )
            .child(when(
                move || matches!(phase.get(), UpdatePhase::Downloading { .. }),
                move || {
                    nsh_base::progress()
                        .test_id("update-progress")
                        .w_full()
                        .value(move || phase.with(progress_percent).unwrap_or_default())
                        .indeterminate(move || phase.with(progress_percent).is_none())
                        .track_style(|s| {
                            s.w_full()
                                .h(px(6.0))
                                .rounded_full()
                                .bg(move || theme().muted)
                                .overflow_hidden()
                        })
                        .indicator_style(|s| s.h_full().rounded_full().bg(palette::brand_accent))
                },
            ))
            .child(when(
                move || matches!(phase.get(), UpdatePhase::Available),
                move || {
                    view()
                        .w_full()
                        .gap_3()
                        .child(when(
                            move || !can_install() || store.has_running_sessions(),
                            move || {
                                if can_install() {
                                    section_description(
                                        "Finish running sessions before updating.",
                                        "请先等待运行中的会话结束再更新。",
                                    )
                                    .into_element()
                                } else {
                                    install_blocked_notice(store).into_element()
                                }
                            },
                        ))
                        .child(when(
                            move || {
                                info.with(|update| {
                                    update
                                        .as_ref()
                                        .and_then(|i| i.notes.as_deref())
                                        .is_some_and(|s| !s.trim().is_empty())
                                })
                            },
                            move || {
                                let notes = info
                                    .get()
                                    .and_then(|update| update.notes)
                                    .unwrap_or_default();
                                update_notes(notes)
                            },
                        ))
                },
            )),
    )
}

fn install_blocked_notice(store: Store) -> impl IntoElement {
    let access = store.update_access();
    let (message, detail) = match &access {
        InstallAccess::Translocated { app } => (
            tr(
                "Peno is running from a temporary read-only copy. Quit Peno, move Peno.app to Applications, then reopen it to enable updates.",
                "Peno 正在从系统的临时只读副本运行。请退出应用，将 Peno.app 移到「应用程序」文件夹后重新打开，即可启用更新。",
            )
            .to_owned(),
            app.display().to_string(),
        ),
        InstallAccess::ReadOnly { app, directory } => (
            format!(
                "{} {}",
                tr(
                    "Updates can't be installed because this folder is not writable:",
                    "无法安装更新，因为该目录不可写："
                ),
                directory.display()
            ),
            app.display().to_string(),
        ),
        InstallAccess::Writable => (String::new(), String::new()),
    };
    let download_url = store.update_download_url();
    view()
        .w_full()
        .gap_2()
        .child(
            text(move || message.clone())
                .test_id("update-install-blocked")
                .text_sm()
                .line_height(px(21.0))
                .text_color(move || theme().muted_foreground),
        )
        .child(
            text(move || detail.clone())
                .test_id("update-install-path")
                .text_xs()
                .line_height(px(18.0))
                .text_color(move || theme().muted_foreground)
                .select_text(),
        )
        .child(when(
            {
                let download_url = download_url.clone();
                move || download_url.is_some()
            },
            move || {
                let url = download_url.clone();
                Button::new(|| tr("Download update", "前往下载页面"))
                    .test_id("update-download")
                    .tone(ButtonTone::Outline)
                    .size(ControlSize::Sm)
                    .on_press(move || {
                        let Some(url) = url.clone() else {
                            return;
                        };
                        spawn(async move {
                            let _ = open_url(url).await;
                        });
                    })
                    .into_element()
            },
        ))
}

fn update_notes(notes: String) -> impl IntoElement {
    nsh_base::text_view()
        .test_id("update-notes")
        .w_full()
        .markdown(move || Some(SharedString::from(notes.clone())))
        .options(MarkdownOptions {
            math: false,
            html: false,
            ..MarkdownOptions::default()
        })
        .text_sm()
        .line_height(px(21.0))
        .text_color(move || theme().muted_foreground)
        .gap_2()
        .selectable(true)
        .links(TextViewLinks::Open)
}
