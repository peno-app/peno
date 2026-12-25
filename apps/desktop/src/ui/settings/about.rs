//! Settings About tab: app identity, version and software updates.

use super::*;
use crate::state::UpdatePhase;

const APP_MANIFEST: &str = include_str!("../../../nsh.json");
const UPDATE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 8v8"/><path d="m8 12 4 4 4-4"/></svg>"#;

pub(super) fn about_tab(store: Store) -> impl IntoElement {
    view()
        .w_full()
        .flex_col()
        .gap(px(18.0))
        .child(about_hero(store))
        .child(updates_card(store))
}

fn manifest_info() -> (Option<String>, Option<u64>) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(APP_MANIFEST) else {
        return (None, None);
    };
    (
        value
            .get("version")
            .and_then(|version| version.as_str())
            .map(str::to_owned),
        value.get("build").and_then(|build| build.as_u64()),
    )
}

fn about_hero(store: Store) -> impl IntoElement {
    let (manifest_version, manifest_build) = manifest_info();
    let version = store.current_version().or(manifest_version);
    let has_version = version.is_some();
    let build = nsh_core::element::app_info()
        .and_then(|info| info.build)
        .or(manifest_build);
    settings_card(
        view()
            .w_full()
            .flex_col()
            .items_center()
            .px(px(24.0))
            .py(px(32.0))
            .child(
                view()
                    .test_id("about-logo")
                    .w(px(92.0))
                    .h(px(92.0))
                    .rounded(px(22.0))
                    .overflow_hidden()
                    .shadow_lg()
                    .child(image(asset!("logo.png")).w_full().h_full()),
            )
            .child(
                text(move || "Peno")
                    .pt(px(18.0))
                    .text_size(px(26.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(move || theme().foreground),
            )
            .child(when(
                move || has_version,
                move || {
                    let version = version.clone();
                    view()
                        .test_id("about-version")
                        .mt(px(9.0))
                        .px(px(11.0))
                        .py(px(4.0))
                        .rounded_full()
                        .bg(move || theme().muted.opacity(0.7))
                        .child(
                            text(move || match version.as_deref() {
                                Some(version) => match build {
                                    Some(build) => format!(
                                        "{} {} ({})",
                                        tr("Version", "版本"),
                                        version,
                                        build
                                    ),
                                    None => format!("{} {}", tr("Version", "版本"), version),
                                },
                                None => String::new(),
                            })
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(move || theme().muted_foreground),
                        )
                },
            ))
            .child(
                text(move || {
                    tr(
                        "A local Agent IDE built with nsh — Rust native UI, no Electron or WebView.",
                        "基于 nsh 构建的本地 Agent IDE — Rust 原生界面，无 Electron 或 WebView。",
                    )
                })
                .mt(px(14.0))
                .max_w(px(520.0))
                .text_center()
                .text_size(px(13.0))
                .text_color(move || theme().muted_foreground),
            ),
    )
}

fn updates_card(store: Store) -> impl IntoElement {
    let phase = store.update_phase_signal();
    let info = store.update_info_signal();
    let can_install = store.update_can_install();
    let busy = move || phase.get().is_busy();
    let unsupported = move || matches!(phase.get(), UpdatePhase::Unsupported);
    let action_disabled = move || {
        busy()
            || unsupported()
            || matches!(phase.get(), UpdatePhase::Available)
                && (!can_install || store.has_running_sessions())
    };
    let primary = move || matches!(phase.get(), UpdatePhase::Available | UpdatePhase::Failed(_));
    let action_label = move || match phase.get() {
        UpdatePhase::Available => tr("Update & Restart", "更新并重启"),
        UpdatePhase::Failed(_) => tr("Try Again", "重试"),
        UpdatePhase::UpToDate => tr("Check Again", "再次检查"),
        UpdatePhase::Checking => tr("Checking…", "检查中…"),
        UpdatePhase::Downloading { .. } | UpdatePhase::Installing | UpdatePhase::Restarting => {
            tr("Updating…", "更新中…")
        }
        UpdatePhase::Unsupported | UpdatePhase::Idle => tr("Check Now", "立即检查"),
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
            Some(update) => format!(
                "{} {}",
                tr("Version available:", "可用版本："),
                update.version
            ),
            None => tr("A new version is available.", "有新版本可用。"),
        },
        UpdatePhase::Downloading { received, total } => match total {
            Some(total) if total > 0 => format!(
                "{} {:.0}%",
                tr("Downloading update…", "正在下载更新…"),
                received as f32 / total as f32 * 100.0
            ),
            _ => tr("Downloading update…", "正在下载更新…"),
        },
        UpdatePhase::Installing => tr("Installing update…", "正在安装更新…"),
        UpdatePhase::Restarting => tr("Restarting to finish the update…", "正在重启以完成更新…"),
        UpdatePhase::Failed(error) => format!("{}: {}", tr("Update failed", "更新失败"), error),
    };
    let on_press = move || match phase.get() {
        UpdatePhase::Available => store.install_update(),
        UpdatePhase::Unsupported => {}
        _ => store.check_for_updates(),
    };
    settings_card(
        view()
            .w_full()
            .flex_col()
            .gap(px(14.0))
            .px(px(18.0))
            .py(px(16.0))
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .gap(px(14.0))
                    .child(
                        view()
                            .flex_none()
                            .w(px(40.0))
                            .h(px(40.0))
                            .rounded(px(11.0))
                            .items_center()
                            .justify_center()
                            .bg(move || theme().primary)
                            .text_color(move || theme().primary_foreground)
                            .shadow_sm()
                            .child(
                                svg(ImageSrc::svg_markup(UPDATE_ICON))
                                    .w(px(18.0))
                                    .h(px(18.0)),
                            ),
                    )
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex_col()
                            .gap(px(3.0))
                            .child(
                                text(move || tr("Check for Updates", "检查更新"))
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || theme().card_foreground),
                            )
                            .child(
                                text(status)
                                    .test_id("update-status")
                                    .text_size(px(12.5))
                                    .text_color(move || theme().muted_foreground),
                            ),
                    )
                    .child(update_action_button(
                        action_label,
                        action_disabled,
                        primary,
                        on_press,
                    )),
            )
            .child(when(
                move || {
                    matches!(phase.get(), UpdatePhase::Available)
                        && info.get().is_some_and(|update| {
                            update
                                .notes
                                .as_deref()
                                .is_some_and(|notes| !notes.trim().is_empty())
                        })
                },
                move || {
                    text(move || {
                        info.get()
                            .and_then(|update| update.notes)
                            .unwrap_or_default()
                    })
                    .test_id("update-notes")
                    .text_size(px(12.5))
                    .text_color(move || theme().muted_foreground)
                },
            ))
            .child(when(
                move || matches!(phase.get(), UpdatePhase::Downloading { .. }),
                move || {
                    nsh_base::progress()
                        .w_full()
                        .value(move || match phase.get() {
                            UpdatePhase::Downloading {
                                received,
                                total: Some(total),
                            } if total > 0 => received as f32 / total as f32 * 100.0,
                            _ => 0.0,
                        })
                        .indeterminate(move || {
                            !matches!(
                                phase.get(),
                                UpdatePhase::Downloading {
                                    total: Some(total),
                                    ..
                                } if total > 0
                            )
                        })
                        .track_style(move |s| {
                            s.w_full()
                                .h(px(6.0))
                                .rounded(px(3.0))
                                .bg(move || theme().muted)
                                .overflow_hidden()
                        })
                        .indicator_style(move |s| {
                            s.h_full().rounded(px(3.0)).bg(move || theme().primary)
                        })
                },
            ))
            .child(when(
                move || matches!(phase.get(), UpdatePhase::Available) && !can_install,
                move || {
                    text(move || {
                        tr(
                            "Move the app to a writable folder to enable updates.",
                            "请将应用移动到可写目录以启用更新。",
                        )
                    })
                    .text_size(px(12.0))
                    .text_color(move || theme().muted_foreground)
                },
            ))
            .child(when(
                move || {
                    matches!(phase.get(), UpdatePhase::Available)
                        && can_install
                        && store.has_running_sessions()
                },
                move || {
                    text(move || {
                        tr(
                            "Finish running sessions before updating.",
                            "请先等待运行中的会话结束再更新。",
                        )
                    })
                    .text_size(px(12.0))
                    .text_color(move || theme().muted_foreground)
                },
            )),
    )
}

fn update_action_button(
    label: impl Fn() -> String + Copy + 'static,
    disabled: impl Fn() -> bool + Copy + 'static,
    primary: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .test_id("update-action")
        .accessibility_label(move || Some(SharedString::from(label())))
        .disabled(disabled)
        .h(px(32.0))
        .px(px(12.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(8.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.45))
        .bg(move || {
            if primary() && !disabled() {
                theme().primary
            } else {
                theme().background.opacity(0.55)
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if primary() && !disabled() {
                    theme().primary
                } else {
                    theme().muted.opacity(0.55)
                }
            })
            .opacity(move || {
                if disabled() {
                    0.55_f32
                } else if primary() {
                    0.88_f32
                } else {
                    1.0_f32
                }
            })
        })
        .active(|s| s.opacity(0.7))
        .transition_colors()
        .cursor_pointer()
        .opacity(move || if disabled() { 0.55_f32 } else { 1.0_f32 })
        .on_press(move |_: &()| on_press())
        .child(
            text(label)
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || {
                    if primary() && !disabled() {
                        theme().primary_foreground
                    } else {
                        theme().foreground
                    }
                }),
        )
}
