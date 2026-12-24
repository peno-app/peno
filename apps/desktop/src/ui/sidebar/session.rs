//! Sidebar session rows.

use super::menus::{session_actions_menu, session_menu_items};
use super::rename::session_rename_editor;
use super::{ITEM_CONTENT_GAP, ITEM_LEAD_COLUMN_WIDTH};

use nsh_base::theme;
use nsh_base::{ContextMenuEvents, button, context_menu};
use nsh_core::prelude::*;

use crate::i18n::tr;
use crate::state::{SessionEntry, SessionStatus, Store, WorkspaceModel};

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
    let spinning = computed(move || {
        !model.attention.get() && matches!(model.meta.get().status, SessionStatus::Running)
    });
    let spin = motion();
    effect(move || {
        if spinning.get() && !reduce_motion() {
            spin.play(MotionPreset::Spin);
        } else {
            spin.reset();
        }
    });
    let row = button()
        .group()
        .w_full()
        .h(px(36.0))
        .my(px(2.0))
        .pr(px(10.0))
        .rounded(px(12.0))
        .border_curve(BorderCurve::Continuous)
        .selected(selected)
        .accessibility_label(move || {
            Some(SharedString::from({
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
            }))
        })
        .flex_row()
        .items_center()
        .gap(px(ITEM_CONTENT_GAP))
        .bg(move || {
            if selected() {
                theme().sidebar_foreground.opacity(0.09)
            } else if model.attention.get() {
                theme().primary.opacity(0.08)
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.bg(move || theme().sidebar_foreground.opacity(0.04)))
        .transition_colors()
        .cursor_pointer()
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
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(ITEM_CONTENT_GAP))
                    .flex_1()
                    .min_w(px(0.0))
                    .child(
                        view()
                            .flex_none()
                            .w(px(ITEM_LEAD_COLUMN_WIDTH))
                            .items_center()
                            .justify_center()
                            .child(
                                view().bind_motion(&spin).child(
                                    text(move || {
                                        let meta = model.meta.get();
                                        if model.attention.get() {
                                            "●"
                                        } else {
                                            match meta.status {
                                                SessionStatus::Running => "◐",
                                                SessionStatus::WaitingPermission => "●",
                                                SessionStatus::Idle => "○",
                                            }
                                        }
                                    })
                                    .text_size(px(11.0))
                                    .text_color(move || {
                                        let meta = model.meta.get();
                                        if model.attention.get() {
                                            theme().primary
                                        } else {
                                            match meta.status {
                                                SessionStatus::Running => theme().primary,
                                                SessionStatus::WaitingPermission => {
                                                    theme().destructive
                                                }
                                                SessionStatus::Idle => theme().muted_foreground,
                                            }
                                        }
                                    }),
                                ),
                            ),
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
                            .text_size(px(13.0))
                            .text_color(move || {
                                if selected() {
                                    theme().sidebar_foreground
                                } else {
                                    theme().sidebar_foreground.opacity(0.82)
                                }
                            })
                            .truncate(),
                    )
                    .child(
                        text(move || format_relative_time(model.meta.with(|meta| meta.updated_at)))
                            .flex_none()
                            .text_size(px(10.5))
                            .text_color(move || theme().muted_foreground),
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
        ));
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
        return tr("just now", "刚刚").to_string();
    }
    let seconds = (now - timestamp_ms) / 1000;
    if seconds < 60 {
        tr("just now", "刚刚").to_string()
    } else if seconds < 3600 {
        let minutes = seconds / 60;
        if chinese {
            format!("{minutes} 分钟前")
        } else if minutes == 1 {
            "1 min ago".to_string()
        } else {
            format!("{minutes} mins ago")
        }
    } else if seconds < 86_400 {
        let hours = seconds / 3600;
        if chinese {
            format!("{hours} 小时前")
        } else if hours == 1 {
            "1 hour ago".to_string()
        } else {
            format!("{hours} hours ago")
        }
    } else {
        let days = seconds / 86_400;
        if chinese {
            format!("{days} 天前")
        } else if days == 1 {
            "1 day ago".to_string()
        } else {
            format!("{days} days ago")
        }
    }
}
