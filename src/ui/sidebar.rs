//! Left sidebar: workspace list + per-workspace session lists.

use nsh_base::theme;
use nsh_core::prelude::*;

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
                    text("Workspaces")
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().muted_foreground),
                )
                .child(
                    view()
                        .test_id("open-folder")
                        .accessible(true)
                        .role(AccessibilityRole::Button)
                        .label("Open Folder")
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .active(|s| s.opacity(0.6))
                        .cursor_pointer()
                        .on_press(move || store.open_folder_dialog())
                        .child(
                            text("Open Folder")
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
                        .child(ghost_button_for_session(store)),
                ),
        )
}

fn sidebar_hint() -> impl IntoElement {
    view().px(px(14.0)).py(px(10.0)).child(
        text("No workspaces yet. Open a project folder to start your first session.")
            .text_size(px(12.0))
            .text_color(move || theme().muted_foreground),
    )
}

/// Bottom "New session" control: greyed out when there is no workspace.
fn ghost_button_for_session(store: Store) -> impl IntoElement {
    let enabled = move || store.active_workspace().is_some();
    view()
        .test_id("new-session")
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label("New Session")
        .disabled(move || !enabled())
        .accessibility_state(move || AccessibilityState {
            disabled: !enabled(),
            ..AccessibilityState::default()
        })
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
            text("+ New Session")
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
                .accessible(true)
                .role(AccessibilityRole::Button)
                .label(move || {
                    let path = workspace.path.get();
                    let name = std::path::Path::new(path.as_ref())
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.to_string());
                    format!("Switch workspace {name}")
                })
                .accessibility_state(move || AccessibilityState {
                    selected: is_active(),
                    ..AccessibilityState::default()
                })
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
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(move || {
            let meta = model.meta.get();
            let state = if model.attention.get() {
                "waiting for you"
            } else {
                match meta.status {
                    SessionStatus::Running => "working",
                    SessionStatus::WaitingPermission => "waiting for approval",
                    SessionStatus::Idle => "idle",
                }
            };
            format!("{} ({state})", meta.title)
        })
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..AccessibilityState::default()
        })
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
                .accessible(true)
                .role(AccessibilityRole::Button)
                .label(move || {
                    format!(
                        "Delete {}",
                        model.meta.with(|meta| meta.title.clone())
                    )
                })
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
