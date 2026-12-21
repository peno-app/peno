//! UI: custom title bar + sidebar + main pane (message list / composer / approval bar).

mod chat;
mod composer;
mod settings;
mod sidebar;
mod workspace_settings;

use nsh_base::theme;
use nsh_core::desktop::WindowPosition;
use nsh_core::element::desktop::current_window;
use nsh_core::prelude::*;
use nsh_core::{GlassEffect, LiveRegion};

use crate::i18n::tr;
use crate::state::{SessionMeta, SessionModel, SessionStatus, Store};

/// Root layout. Called from `app_window().content(..)` where `current_window()` is the main window.
pub fn shell(store: Store) -> impl IntoElement {
    current_window().on_focus_change(move |focused| store.on_window_focus(focused));

    view()
        .flex_1()
        .w_full()
        .h_full()
        .flex_col()
        .bg(AdaptiveColor::TRANSPARENT)
        .text_color(move || theme().foreground)
        .child(
            view()
                .flex_1()
                .w_full()
                .flex_row()
                .overflow_hidden()
                .child(sidebar::sidebar(store))
                .child(main_pane(store)),
        )
        .child(
            nsh_core::element::desktop::window()
                .id("settings")
                .parent("main")
                .default_position(WindowPosition::ParentCenter)
                .default_size(Size {
                    width: px(860.0),
                    height: px(620.0),
                })
                .title(move || tr("Settings", "设置"))
                .open(move || store.settings_open_signal().get())
                .on_open_change(move |event| {
                    if !event.open {
                        store.close_settings();
                    }
                })
                .content(move || settings::settings_panel(store)),
        )
        .child(
            nsh_core::element::desktop::window()
                .id("workspace-settings")
                .parent("main")
                .default_position(WindowPosition::ParentCenter)
                .default_size(Size {
                    width: px(620.0),
                    height: px(580.0),
                })
                .title(move || tr("Workspace Settings", "工作区设置"))
                .open(move || store.workspace_settings_signal().get().is_some())
                .on_open_change(move |event| {
                    if !event.open {
                        store.close_workspace_settings();
                    }
                })
                .content(move || {
                    if let Some(id) = store.workspace_settings_signal().get() {
                        if let Some(workspace) = store.workspace_by_id(id) {
                            return workspace_settings::workspace_settings(store, workspace)
                                .into_element();
                        }
                    }
                    view().into_element()
                }),
        )
}

fn main_pane(store: Store) -> impl IntoElement {
    view()
        .flex_1()
        .h_full()
        .min_w(px(0.0))
        .flex_col()
        .bg(move || theme().background)
        .child(dynamic(move || {
            let Some(workspace) = store.active_workspace() else {
                return empty_state(store).into_element();
            };
            let _ = workspace;
            match store.active_session() {
                Some(session) => session_pane(store, session).into_element(),
                None => empty_state(store).into_element(),
            }
        }))
}

fn empty_state(store: Store) -> impl IntoElement {
    view()
        .flex_1()
        .w_full()
        .h_full()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(14.0))
        .px(px(32.0))
        .child(
            text(move || tr("Code with Claude Code, natively", "原生体验，与 Claude Code 一起编程"))
                .role(AccessibilityRole::Header)
                .accessibility_level(1)
                .text_size(px(22.0))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            text(move || {
                tr(
                    "Open a local folder to get started. Sessions run the local claude in the project directory, with streaming replies and permission approvals right here.",
                    "打开本地文件夹即可开始。会话会在项目目录中运行本地 Agent，并在此处实时显示流式回复和权限审批。",
                )
            })
                .text_size(px(14.0))
                .text_color(move || theme().muted_foreground)
                .text_center(),
        )
        .child(primary_button_with_label(
            "Open Folder",
            "打开文件夹",
            "Open Folder to Start",
            "打开文件夹以开始",
            move || {
                store.open_folder_dialog();
            },
        ))
}

fn session_pane(store: Store, session: SessionModel) -> impl IntoElement {
    view()
        .flex_1()
        .w_full()
        .h_full()
        .min_w(px(0.0))
        .flex_col()
        .child(session_header(store, session))
        .child(chat::messages(store, session))
        .child(composer::composer(store, session))
}

fn session_header(store: Store, session: SessionModel) -> impl IntoElement {
    let waiting = computed(move || {
        let mut count = 0usize;
        for workspace in store.workspaces_signal().get() {
            for entry in workspace.sessions.get() {
                if entry.model.attention.get() {
                    count += 1;
                }
            }
        }
        count
    });
    view()
        .w_full()
        .h(px(48.0))
        .flex_none()
        .px(px(24.0))
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .window_drag(true)
        .child(
            text(move || session.meta.with(|meta| meta.title.clone()))
                .flex_1()
                .text_size(px(14.5))
                .font_weight(FontWeight::SEMIBOLD)
                .truncate(),
        )
        .child(when(move || waiting.get() > 0, move || {
            text(move || {
                format!(
                    "● {} {}",
                    waiting.get(),
                    tr("waiting for you", "等待你处理")
                )
            })
            .role(AccessibilityRole::Status)
            .accessibility_live_region(|| LiveRegion::Polite)
            .text_size(px(11.5))
            .text_color(move || theme().primary)
        }))
        .child(
            text(move || session.meta.with(|meta| meta.provider.display_name().to_owned()))
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground),
        )
        .child(
            text(move || {
                let meta = session.meta.get();
                status_label(&meta)
            })
            .role(AccessibilityRole::Status)
            .accessibility_live_region(|| LiveRegion::Polite)
            .text_size(px(12.0))
            .text_color(move || status_color(&session.meta.get())),
        )
}

fn status_label(meta: &SessionMeta) -> String {
    let cost = meta
        .cost_usd
        .map(|cost| format!(" · ${cost:.3}"))
        .unwrap_or_default();
    match meta.status {
        SessionStatus::Idle => format!("{}{cost}", tr("Idle", "空闲")),
        SessionStatus::Running => tr("Working…", "运行中…"),
        SessionStatus::WaitingPermission => tr("Waiting for approval", "等待审批"),
    }
}

fn status_color(meta: &SessionMeta) -> AdaptiveColor {
    match meta.status {
        SessionStatus::Idle => theme().muted_foreground,
        SessionStatus::Running => theme().primary,
        SessionStatus::WaitingPermission => theme().destructive,
    }
}

/// Compact token count for status text and tooltips (`1.2K`, `3.4M`).
pub(crate) fn format_tokens(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1_000 {
        format!("{:.1}K", tokens as f64 / 1_000.0)
    } else {
        tokens.to_string()
    }
}

/// Generation speed in output tokens per second.
pub(crate) fn format_speed(tps: f64) -> String {
    if tps >= 100.0 {
        format!("{tps:.0} tok/s")
    } else {
        format!("{tps:.1} tok/s")
    }
}

/// Primary-accent button with press feedback.
pub(crate) fn primary_button(
    label_en: &'static str,
    label_zh: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    primary_button_with_label(label_en, label_zh, label_en, label_zh, on_press)
}

pub(crate) fn primary_button_with_label(
    label_en: &'static str,
    label_zh: &'static str,
    accessibility_en: &'static str,
    accessibility_zh: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    view()
        .px(px(18.0))
        .h(px(36.0))
        .rounded_full()
        .border_curve(BorderCurve::Circular)
        .backdrop_blur(px(20.0))
        .backdrop_saturate(1.4)
        .glass_effect(GlassEffect::Regular.interactive())
        .glass_tint_color(move || Some(theme().primary.opacity(0.78)))
        .bg(AdaptiveColor::TRANSPARENT)
        .items_center()
        .justify_center()
        .active(|s| s.opacity(0.8))
        .cursor_pointer()
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(move || tr(accessibility_en, accessibility_zh))
        .on_press(move || on_press())
        .child(
            text(move || tr(label_en, label_zh))
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().primary_foreground),
        )
}

/// Secondary button (outlined, no fill).
pub(crate) fn ghost_button(
    label_en: &'static str,
    label_zh: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    view()
        .px(px(18.0))
        .h(px(36.0))
        .rounded_full()
        .border_curve(BorderCurve::Circular)
        .backdrop_blur(px(20.0))
        .backdrop_saturate(1.4)
        .glass_effect(GlassEffect::Regular.interactive())
        .glass_tint_color(move || Some(theme().foreground.opacity(0.06)))
        .bg(AdaptiveColor::TRANSPARENT)
        .items_center()
        .justify_center()
        .active(|s| s.opacity(0.75))
        .cursor_pointer()
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(move || tr(label_en, label_zh))
        .on_press(move || on_press())
        .child(
            text(move || tr(label_en, label_zh))
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().foreground),
        )
}
