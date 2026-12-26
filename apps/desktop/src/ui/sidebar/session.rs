//! Sidebar session rows.

use super::menus::{session_actions_menu, session_menu_items};
use super::rename::session_rename_editor;
use nsh_base::theme;
use nsh_base::{ContextMenuEvents, context_menu};
use nsh_core::prelude::*;

use crate::i18n::tr;
use crate::state::{SessionEntry, SessionStatus, Store, WorkspaceModel};
use crate::ui::controls::{ControlSize, RowButton, RowTone};
use crate::ui::theme::{rail_bg, rail_foreground, rail_muted, warning_color};

pub(super) fn session_row(
    store: Store,
    workspace: WorkspaceModel,
    entry: SessionEntry,
    workspace_index: usize,
) -> impl IntoElement {
    let model = entry.model;
    let active_workspace = store.active_workspace_index_signal();
    let selected = move || {
        active_workspace.get() == Some(workspace_index) && workspace.active.get() == Some(entry.id)
    };
    let menu_open = signal(false);
    let context_open = signal(false);
    let renaming = signal(false);
    let rename_draft = signal(String::new());
    let rename_request = store.session_rename_request_signal();
    effect(move || {
        if rename_request.get() == Some(entry.id) {
            store.clear_session_rename_request();
            if !renaming.get_untracked() {
                rename_draft.set(model.meta.with_untracked(|meta| meta.title.clone()));
                renaming.set(true);
            }
        }
    });
    let provider = model.meta.with_untracked(|meta| meta.provider);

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
    .on_press(move || {
        if !renaming.get_untracked() {
            store.select_in_workspace(workspace, entry.id);
        }
    })
    .child(when(
        move || renaming.get(),
        move || session_rename_editor(store, workspace, entry, renaming, rename_draft),
    ))
    .child(when(
        move || !renaming.get(),
        move || {
            let badge = view()
                .absolute()
                .bottom(px(-1.0))
                .right(px(-1.0))
                .w(px(7.0))
                .h(px(7.0))
                .rounded_full()
                .bg(move || {
                    if model.attention.get()
                        || model.meta.get().status == SessionStatus::WaitingPermission
                    {
                        warning_color()
                    } else {
                        crate::ui::theme::brand_accent()
                    }
                })
                .border_1()
                .border_color(move || rail_bg());

            view()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .flex_1()
                .min_w(px(0.0))
                .child(
                    view()
                        .relative()
                        .flex_none()
                        .w(px(20.0))
                        .h(px(20.0))
                        .items_center()
                        .justify_center()
                        .child(crate::ui::controls::agent_icon_tile(provider, 20.0))
                        .child(when(
                            move || {
                                model.attention.get()
                                    || model.meta.with(|meta| {
                                        matches!(
                                            meta.status,
                                            SessionStatus::Running
                                                | SessionStatus::WaitingPermission
                                        )
                                    })
                            },
                            move || badge.clone(),
                        )),
                )
                .child(when(
                    move || model.meta.with(|meta| meta.automation_id.is_some()),
                    move || {
                        view()
                            .flex_none()
                            .text_color(move || rail_muted())
                            .child(super::icons::icon_sized(super::icons::CLOCK_ICON, 12.0))
                    },
                ))
                .child(
                    text(move || model.meta.with(|meta| meta.title.clone()))
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || {
                            if selected() {
                                AdaptiveColor::rgb(0xFFF9EF, 0xFFF9EF)
                            } else {
                                rail_foreground().opacity(0.92)
                            }
                        })
                        .truncate(),
                )
                .child(
                    text(move || format_relative_time(model.meta.with(|meta| meta.updated_at)))
                        .flex_none()
                        .text_size(px(11.0))
                        .text_color(move || rail_muted().opacity(0.85)),
                )
                .child(session_actions_menu(
                    store,
                    workspace,
                    entry,
                    menu_open,
                    renaming,
                    rename_draft,
                ))
        },
    ))
    .into_element();
    let row = view().my(px(2.0)).child(row);
    context_menu()
        .open(move || context_open.get())
        .close_on_press_outside(false)
        .disabled(move || renaming.get())
        .on_open_change(move |event: &ContextMenuEvents| {
            if let ContextMenuEvents::OpenChange(open, _) = event {
                context_open.set(*open);
            }
        })
        .on_cancel(move || context_open.set(false))
        .popup_style(|s| {
            s.w(px(186.0))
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
        .child(session_menu_items(
            store,
            workspace,
            entry,
            context_open,
            renaming,
            rename_draft,
        ))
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
