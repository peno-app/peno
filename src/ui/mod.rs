//! UI: custom title bar + sidebar + main pane (message list / composer / approval bar).

mod chat;
mod composer;
mod settings;
mod sidebar;

use nsh_base::theme;
use nsh_core::desktop::{TitleBarOptions, TitleBarStyle, WindowAttributes};
use nsh_core::element::desktop::{current_window, title_bar};
use nsh_core::prelude::*;
use nsh_core::LiveRegion;

use crate::i18n::tr;
use crate::state::{SessionMeta, SessionModel, SessionStatus, Store};

/// Root layout. Called from `app_window().content(..)` where `current_window()` is the main window.
pub fn shell(store: Store) -> impl IntoElement {
    // Custom title bar (leaves room for the traffic lights on macOS).
    let mut bar = TitleBarOptions::default();
    bar.style = TitleBarStyle::Hidden;
    bar.height = Some(px(44.0));
    let mut attributes = WindowAttributes::default();
    attributes.title_bar = Some(bar);
    current_window().set(attributes);
    current_window().on_focus_change(move |focused| store.on_window_focus(focused));

    view()
        .flex_1()
        .w_full()
        .h_full()
        .flex_col()
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .child(titlebar(store))
        .child(
            dynamic(move || {
                if store.settings_open_signal().get() {
                    settings::settings_panel(store).into_element()
                } else {
                    view()
                        .flex_1()
                        .w_full()
                        .flex_row()
                        .overflow_hidden()
                        .child(sidebar::sidebar(store))
                        .child(main_pane(store))
                        .into_element()
                }
            }),
        )
}

fn titlebar(store: Store) -> impl IntoElement {
    view()
        .h(px(44.0))
        .w_full()
        .flex_none()
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .window_drag(true)
        .pl(move || title_bar().left + px(12.0))
        .pr(move || title_bar().right + px(14.0))
        .bg(move || theme().background)
        .border_b_1()
        .border_b_color(move || theme().border)
        .child(
            text("Native Agent IDE")
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            text(move || {
                store
                    .active_workspace()
                    .map(|workspace| workspace.path.get_untracked().to_string())
                    .unwrap_or_default()
            })
            .flex_1()
            .text_size(px(12.0))
            .text_color(move || theme().muted_foreground)
            .truncate(),
        )
        .child(
            view()
                .test_id("settings-open")
                .accessible(true)
                .role(AccessibilityRole::Button)
                .label(move || tr("Settings", "设置"))
                .px(px(10.0))
                .py(px(5.0))
                .rounded(px(7.0))
                .border_1()
                .border_color(move || theme().border)
                .active(|s| s.opacity(0.7))
                .cursor_pointer()
                .on_press(move || store.open_settings())
                .child(
                    text(move || tr("Settings", "设置"))
                        .text_size(px(12.0))
                        .text_color(move || theme().foreground),
                ),
        )
        .child(
            text(move || {
                let mut waiting = 0usize;
                for workspace in store.workspaces_signal().get() {
                    for entry in workspace.sessions.get() {
                        if entry.model.attention.get() {
                            waiting += 1;
                        }
                    }
                }
                if waiting > 0 {
                    format!("● {waiting} {}", tr("waiting for you", "等待你处理"))
                } else {
                    String::new()
                }
            })
            .role(AccessibilityRole::Status)
            .accessibility_live_region(|| LiveRegion::Polite)
            .text_size(px(12.0))
            .text_color(move || theme().primary),
        )
}

fn main_pane(store: Store) -> impl IntoElement {
    view()
        .flex_1()
        .h_full()
        .min_w(px(0.0))
        .flex_col()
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
        .child(session_header(session))
        .child(chat::messages(store, session))
        .child(composer::composer(store, session))
}

fn session_header(session: SessionModel) -> impl IntoElement {
    view()
        .w_full()
        .flex_none()
        .px(px(24.0))
        .py(px(10.0))
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .border_b_1()
        .border_b_color(move || theme().border)
        .child(
            text(move || session.meta.with(|meta| meta.title.clone()))
                .flex_1()
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .truncate(),
        )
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
        .px(px(14.0))
        .py(px(8.0))
        .rounded(move || theme().radius)
        .bg(move || theme().primary)
        .active(|s| s.opacity(0.75))
        .cursor_pointer()
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(move || tr(accessibility_en, accessibility_zh))
        .on_press(move || on_press())
        .child(
            text(move || tr(label_en, label_zh))
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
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
        .px(px(12.0))
        .py(px(8.0))
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .active(|s| s.opacity(0.7))
        .cursor_pointer()
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(move || tr(label_en, label_zh))
        .on_press(move || on_press())
        .child(
            text(move || tr(label_en, label_zh))
                .text_size(px(13.0)),
        )
}
