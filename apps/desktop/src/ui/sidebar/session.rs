//! Sidebar session rows.

use super::menus::{session_actions_menu, session_menu_items};
use nsh_base::theme;
use nsh_base::{ContextMenuEvents, context_menu};
use nsh_core::prelude::*;

use crate::i18n::tr;
use crate::state::{SessionEntry, SessionStatus, Store, WorkspaceModel};
use crate::ui::controls::{ControlSize, RowButton, RowTone};
use crate::ui::theme::{accent_ink, signal_icon, warning_color};

pub(super) fn session_row(
    store: Store,
    workspace: WorkspaceModel,
    entry: SessionEntry,
) -> impl IntoElement {
    let model = entry.model;
    let selected = move || {
        store.active_workspace() == Some(workspace) && workspace.active.get() == Some(entry.id)
    };
    let menu_open = signal(false);
    let context_open = signal(false);
    let provider = computed(move || model.meta.with(|meta| meta.provider));
    let waiting = move || {
        model.attention.get()
            || model
                .meta
                .with(|meta| meta.status == SessionStatus::WaitingPermission)
    };
    let running = move || {
        model
            .meta
            .with(|meta| meta.status == SessionStatus::Running)
    };

    let row = RowButton::new(move || {
        let meta = model.meta.get();
        let state = if model.attention.get() {
            tr("waiting for you", "等待你处理")
        } else {
            match meta.status {
                SessionStatus::Running => tr("working", "运行中"),
                SessionStatus::WaitingPermission => tr("waiting for approval", "等待审批"),
                SessionStatus::Idle => tr("idle", "空闲"),
            }
        };
        format!("{} ({state})", meta.title)
    })
    .tone(RowTone::Sidebar)
    .size(ControlSize::Lg)
    .selected(selected)
    .highlighted(move || model.attention.get())
    .on_press(move || store.select_in_workspace(workspace, entry.id))
    .child(
        view()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .flex_1()
            .min_w(px(0.0))
            .child(
                view()
                    .flex_none()
                    .text_color(move || {
                        if selected() {
                            theme().sidebar_foreground
                        } else {
                            theme().muted_foreground
                        }
                    })
                    .child(dynamic(move || {
                        crate::ui::controls::provider_icon_view(provider.get(), 16.0).into_element()
                    })),
            )
            .child(when(
                move || model.meta.with(|meta| meta.automation_id.is_some()),
                move || {
                    view()
                        .flex_none()
                        .text_color(move || theme().muted_foreground)
                        .child(super::icons::icon_sized(super::icons::CLOCK_ICON, 12.0))
                },
            ))
            .child(
                text(move || model.meta.with(|meta| meta.title.clone()))
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(13.0))
                    .style_when(selected, |s| s.font_weight(FontWeight::MEDIUM))
                    .text_color(move || {
                        if selected() {
                            theme().sidebar_foreground
                        } else {
                            theme().muted_foreground
                        }
                    })
                    .truncate(),
            )
            .child(when(
                move || waiting() || running(),
                move || {
                    view()
                        .flex_none()
                        .text_color(move || {
                            if waiting() {
                                warning_color()
                            } else {
                                accent_ink()
                            }
                        })
                        .child(dynamic(move || {
                            let mark = if waiting() {
                                crate::ui::controls::SHIELD_ICON
                            } else {
                                signal_icon()
                            };
                            super::icons::icon_sized(mark, 16.0)
                        }))
                },
            ))
            .child(
                view()
                    .relative()
                    .flex_none()
                    .min_w(px(24.0))
                    .h(px(24.0))
                    .justify_center()
                    .items_end()
                    .child(when(
                        move || !selected() && !waiting() && !running(),
                        move || {
                            text(move || {
                                format_relative_time(model.meta.with(|meta| meta.updated_at))
                            })
                            .text_size(px(12.0))
                            .text_color(move || theme().muted_foreground)
                            .opacity(move || if menu_open.get() { 0.0_f32 } else { 1.0 })
                            .group_hover(|s| s.opacity(0.0))
                            .group_focus_within(|s| s.opacity(0.0))
                        },
                    ))
                    .child(
                        view()
                            .absolute()
                            .right(px(0.0))
                            .top(px(0.0))
                            .opacity(move || {
                                if selected() || menu_open.get() {
                                    1.0_f32
                                } else {
                                    0.0
                                }
                            })
                            .group_hover(|s| s.opacity(1.0))
                            .group_focus_within(|s| s.opacity(1.0))
                            .child(session_actions_menu(store, workspace, entry, menu_open)),
                    ),
            ),
    )
    .into_element();
    let row = view().my(px(2.0)).child(row);
    context_menu()
        .open(move || context_open.get())
        .close_on_press_outside(false)
        .on_open_change(move |event: &ContextMenuEvents| {
            if let ContextMenuEvents::OpenChange(open, _) = event {
                context_open.set(*open);
            }
        })
        .on_cancel(move || context_open.set(false))
        .popup_style(|s| {
            s.w(px(246.0))
                .p(px(6.0))
                .rounded(px(14.0))
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .border_color(theme().border.opacity(0.45))
                .bg(theme().card)
                .shadow_md()
                .flex_col()
                .gap(px(2.0))
        })
        .trigger(row)
        .child(session_menu_items(store, workspace, entry, context_open))
}

pub(super) fn format_relative_time(timestamp_ms: u64) -> String {
    if timestamp_ms == 0 {
        return String::new();
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0);
    let chinese = crate::i18n::chinese();
    if now <= timestamp_ms {
        return tr("now", "刚刚").to_string();
    }
    let seconds = (now - timestamp_ms) / 1000;
    if seconds < 60 {
        tr("now", "刚刚").to_string()
    } else if seconds < 3600 {
        let minutes = seconds / 60;
        if chinese {
            format!("{minutes} 分钟")
        } else {
            format!("{minutes}m")
        }
    } else if seconds < 86_400 {
        let hours = seconds / 3600;
        if chinese {
            format!("{hours} 小时")
        } else {
            format!("{hours}h")
        }
    } else if seconds < 2 * 86_400 {
        tr("Yesterday", "昨天").to_string()
    } else {
        let days = seconds / 86_400;
        if chinese {
            format!("{days} 天")
        } else {
            format!("{days}d")
        }
    }
}
