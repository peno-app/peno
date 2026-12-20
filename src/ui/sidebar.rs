//! Left sidebar: workspace list + per-workspace session lists.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::agent::provider::{ALL_PROVIDERS, ProviderKind};
use crate::state::{SessionEntry, SessionStatus, Store, WorkspaceModel};

pub fn sidebar(store: Store) -> impl IntoElement {
    let workspaces = store.workspaces_signal();
    view()
        .w(px(270.0))
        .h_full()
        .flex_none()
        .flex_col()
        .bg(move || theme().sidebar)
        .border_r_1()
        .border_r_color(move || theme().sidebar_border)
        .child(
            view()
                .flex_none()
                .px(px(14.0))
                .pt(px(12.0))
                .pb(px(10.0))
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    text("工作区")
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().muted_foreground),
                )
                .child(
                    view()
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .active(|s| s.opacity(0.6))
                        .cursor_pointer()
                        .on_press(move || store.open_folder_dialog())
                        .child(
                            text("打开文件夹")
                                .text_size(px(12.0))
                                .text_color(move || theme().sidebar_foreground),
                        ),
                ),
        )
        .child(
            scroll()
                .flex_1()
                .w_full()
                .child(
                    when(
                        move || workspaces.get().is_empty(),
                        move || sidebar_hint(),
                    )
                    .otherwise(move || {
                        each(
                            workspaces,
                            |workspace| workspace.id,
                            move |workspace, index| {
                                workspace_block(store, workspace.get(), index.get())
                            },
                        )
                    }),
                )
                .child(
                    view()
                        .px(px(12.0))
                        .pt(px(12.0))
                        .pb(px(14.0))
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            text("Agent")
                                .text_size(px(11.0))
                                .text_color(move || theme().muted_foreground),
                        )
                        .child(provider_selector(store))
                        .child(ghost_button_for_session(store)),
                ),
        )
}

/// Provider chips for the next new session.
fn provider_selector(store: Store) -> impl IntoElement {
    let selected = store.new_session_provider_signal();
    view()
        .w_full()
        .flex_row()
        .gap(px(6.0))
        .children(ALL_PROVIDERS.iter().map(move |kind| {
            let kind = *kind;
            let is_selected = move || selected.get() == kind;
            view()
                .test_id(match kind {
                    ProviderKind::Claude => "provider-claude",
                    ProviderKind::Pi => "provider-pi",
                })
                .flex_1()
                .items_center()
                .px(px(8.0))
                .py(px(5.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(move || {
                    if is_selected() {
                        theme().primary
                    } else {
                        theme().sidebar_border
                    }
                })
                .bg(move || {
                    if is_selected() {
                        theme().primary
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .active(|s| s.opacity(0.7))
                .cursor_pointer()
                .on_press(move || store.set_new_session_provider(kind))
                .child(
                    text(kind.display_name())
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || {
                            if is_selected() {
                                theme().primary_foreground
                            } else {
                                theme().sidebar_foreground
                            }
                        }),
                )
        }))
}

fn sidebar_hint() -> impl IntoElement {
    view().px(px(14.0)).py(px(10.0)).child(
        text("还没有工作区。打开一个项目文件夹，开始第一个会话。")
            .text_size(px(12.0))
            .text_color(move || theme().muted_foreground),
    )
}

/// Bottom "New session" control: greyed out when there is no workspace.
fn ghost_button_for_session(store: Store) -> impl IntoElement {
    let enabled = move || store.active_workspace().is_some();
    view()
        .w_full()
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(move || theme().sidebar_border)
        .items_center()
        .active(|s| s.opacity(0.65))
        .cursor_pointer()
        .opacity(move || if enabled() { 1.0_f32 } else { 0.4_f32 })
        .on_press(move || store.new_session())
        .child(
            text("+ 新建会话")
                .text_size(px(13.0))
                .text_color(move || theme().sidebar_foreground),
        )
}

fn workspace_block(store: Store, workspace: WorkspaceModel, index: usize) -> impl IntoElement {
    let active_index = store.active_workspace_index();
    let is_active = move || active_index == Some(index);
    let name = move || {
        let path = workspace.path.get();
        std::path::Path::new(path.as_ref())
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string())
    };
    let path = move || workspace.path.get().to_string();
    view()
        .w_full()
        .flex_col()
        .py(px(6.0))
        .child(
            view()
                .w_full()
                .px(px(12.0))
                .py(px(4.0))
                .flex_col()
                .gap(px(1.0))
                .on_press(move || store.open_workspace_at(index))
                .child(
                    text(name)
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || {
                            if is_active() {
                                theme().sidebar_foreground
                            } else {
                                theme().muted_foreground
                            }
                        }),
                )
                .child(
                    text(path)
                        .text_size(px(11.0))
                        .text_color(move || theme().muted_foreground)
                        .truncate(),
                ),
        )
        .child(each(
            move || workspace.sessions.get(),
            |entry: &SessionEntry| entry.id,
            move |entry, _| session_row(store, workspace, entry.get()),
        ))
}

fn session_row(
    store: Store,
    workspace: WorkspaceModel,
    entry: SessionEntry,
) -> impl IntoElement {
    let model = entry.model;
    let selected = move || workspace.active.get() == Some(entry.id);
    view()
        .h(px(32.0))
        .mx(px(6.0))
        .px(px(10.0))
        .rounded(px(7.0))
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .bg(move || {
            if selected() {
                theme().sidebar_accent
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .active(|s| s.opacity(0.7))
        .cursor_pointer()
        .on_press(move || store.select_in_workspace(workspace, entry.id))
        .child(
            text(move || {
                let meta = model.meta.get();
                let attention = model.attention.get();
                if attention {
                    "●"
                } else {
                    match meta.status {
                        SessionStatus::Running => "◐",
                        SessionStatus::WaitingPermission => "●",
                        SessionStatus::Idle => "○",
                    }
                }
            })
            .text_size(px(12.0))
            .text_color(move || {
                let meta = model.meta.get();
                if model.attention.get() {
                    theme().primary
                } else {
                    match meta.status {
                        SessionStatus::Running => theme().primary,
                        SessionStatus::WaitingPermission => theme().destructive,
                        SessionStatus::Idle => theme().muted_foreground,
                    }
                }
            }),
        )
        .child(
            text(move || model.meta.with(|meta| meta.title.clone()))
                .flex_1()
                .text_size(px(13.0))
                .text_color(move || theme().sidebar_foreground)
                .truncate(),
        )
        .child(
            view()
                .px(px(4.0))
                .rounded(px(4.0))
                .active(|s| s.opacity(0.5))
                .cursor_pointer()
                .on_press(move || store.delete_session_in(workspace, entry.id))
                .child(
                    text("×")
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
}
