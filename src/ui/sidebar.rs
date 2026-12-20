//! Left sidebar: collapsible workspace groups and their sessions.

use nsh_base::theme;
use nsh_core::element::{ImageSrc, svg};
use nsh_core::prelude::*;

use crate::i18n::tr;
use crate::state::{SessionEntry, SessionStatus, Store, WorkspaceModel};

const FOLDER_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>"#;
const BRANCH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="6" y1="3" x2="6" y2="15"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M18 9a9 9 0 0 1-9 9"/></svg>"#;

fn icon(markup: &str) -> impl IntoElement {
    svg(ImageSrc::svg_markup(markup)).flex_none().w(px(14.0)).h(px(14.0))
}

pub fn sidebar(store: Store) -> impl IntoElement {
    let workspaces = store.workspaces_signal();
    view()
        .w(px(280.0))
        .h_full()
        .flex_none()
        .flex_col()
        .bg(move || theme().sidebar)
        .border_r_1()
        .border_r_color(move || theme().sidebar_border)
        .child(
            view()
                .flex_none()
                .px(px(12.0))
                .pt(px(12.0))
                .pb(px(8.0))
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    text(move || tr("Workspaces", "工作区"))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().muted_foreground),
                )
                .child(
                    view()
                        .test_id("open-folder")
                        .accessible(true)
                        .role(AccessibilityRole::Button)
                        .label(move || tr("Open Folder", "打开文件夹"))
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .px(px(7.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .active(|s| s.opacity(0.6))
                        .hover(|s| s.bg(move || theme().sidebar_accent))
                        .transition_colors()
                        .cursor_pointer()
                        .on_press(move || store.open_folder_dialog())
                        .child(
                            view()
                                .text_color(move || theme().muted_foreground)
                                .child(icon(FOLDER_ICON)),
                        )
                        .child(
                            text(move || tr("Open Folder", "打开文件夹"))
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
                        .px(px(10.0))
                        .pt(px(8.0))
                        .pb(px(14.0))
                        .child(ghost_button_for_session(store)),
                ),
        )
}

fn sidebar_hint() -> impl IntoElement {
    view()
        .px(px(16.0))
        .py(px(24.0))
        .flex_col()
        .items_center()
        .gap(px(8.0))
        .child(
            view()
                .w(px(36.0))
                .h(px(36.0))
                .rounded(px(10.0))
                .bg(move || theme().sidebar_accent)
                .items_center()
                .justify_center()
                .text_color(move || theme().muted_foreground)
                .child(icon(FOLDER_ICON)),
        )
        .child(
            text(move || tr("No workspaces yet", "暂无工作区"))
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().sidebar_foreground),
        )
        .child(
            text(move || tr("Open a project folder to start a session.", "打开项目文件夹以开始会话。"))
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground)
                .text_center(),
        )
}

/// Bottom "New session" control: greyed out when there is no workspace.
fn ghost_button_for_session(store: Store) -> impl IntoElement {
    let enabled = move || store.active_workspace().is_some();
    view()
        .test_id("new-session")
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(move || tr("New Session", "新建会话"))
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
        .flex_row()
        .items_center()
        .justify_center()
        .hover(|s| s.bg(move || theme().sidebar_accent))
        .transition_colors()
        .active(|s| s.opacity(0.65))
        .cursor_pointer()
        .opacity(move || if enabled() { 1.0_f32 } else { 0.4_f32 })
        .on_press(move || store.new_session())
        .child(
            text(move || tr("+ New Session", "+ 新建会话"))
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().sidebar_foreground),
        )
}

/// A chevron that points right while the project folder is collapsed.
fn folder_chevron(collapsed: Signal<bool>) -> impl IntoElement {
    let angle = animated_value(0.0);
    effect(move || {
        let target = if collapsed.get() { -90.0 } else { 0.0 };
        if reduce_motion() {
            angle.set(target);
        } else {
            let _ = angle.timing(target, 140.0, Easing::EaseOut);
        }
    });
    text("▾")
        .text_size(px(10.0))
        .text_color(move || theme().muted_foreground)
        .bind_rotate(&angle)
}

fn workspace_block(store: Store, workspace: WorkspaceModel, index: usize) -> impl IntoElement {
    let active_index = store.active_workspace_index();
    let is_active = move || active_index == Some(index);
    let collapsed = signal(false);
    let name = move || {
        let path = workspace.path.get();
        std::path::Path::new(path.as_ref())
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string())
    };
    let path = move || workspace.path.get().to_string();
    view()
        .group()
        .w_full()
        .flex_col()
        .py(px(2.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_start()
                .gap(px(2.0))
                .px(px(8.0))
                .pt(px(4.0))
                .child(
                    view()
                        .accessible(true)
                        .role(AccessibilityRole::Button)
                        .label(move || {
                            if collapsed.get() {
                                format!("{} {}", tr("Expand", "展开"), name())
                            } else {
                                format!("{} {}", tr("Collapse", "折叠"), name())
                            }
                        })
                        .accessibility_state(move || AccessibilityState {
                            expanded: Some(!collapsed.get()),
                            ..AccessibilityState::default()
                        })
                        .mt(px(8.0))
                        .w(px(18.0))
                        .h(px(20.0))
                        .rounded(px(5.0))
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .active(|s| s.opacity(0.6))
                        .on_press(move || collapsed.update(|v| *v = !*v))
                        .child(folder_chevron(collapsed)),
                )
                .child(
                    view()
                        .accessible(true)
                        .role(AccessibilityRole::Button)
                        .label(move || format!("{} {}", tr("Switch workspace", "切换工作区"), name()))
                        .accessibility_state(move || AccessibilityState {
                            selected: is_active(),
                            ..AccessibilityState::default()
                        })
                        .flex_1()
                        .min_w(px(0.0))
                        .px(px(6.0))
                        .py(px(5.0))
                        .rounded(px(7.0))
                        .flex_col()
                        .gap(px(2.0))
                        .bg(move || {
                            if is_active() {
                                theme().sidebar_accent
                            } else {
                                AdaptiveColor::TRANSPARENT
                            }
                        })
                        .hover(|s| s.bg(move || theme().sidebar_accent))
                        .transition_colors()
                        .cursor_pointer()
                        .on_press(move || store.open_workspace_at(index))
                        .child(
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    view()
                                        .text_color(move || {
                                            if is_active() {
                                                theme().sidebar_foreground
                                            } else {
                                                theme().muted_foreground
                                            }
                                        })
                                        .child(icon(FOLDER_ICON)),
                                )
                                .child(
                                    text(name)
                                        .flex_1()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || {
                                            if is_active() {
                                                theme().sidebar_foreground
                                            } else {
                                                theme().muted_foreground
                                            }
                                        })
                                        .truncate(),
                                )
                                .child(
                                    text(move || workspace.sessions.with(Vec::len).to_string())
                                        .text_size(px(10.5))
                                        .text_color(move || theme().muted_foreground),
                                ),
                        )
                        .child(
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    text(path)
                                        .flex_1()
                                        .text_size(px(11.0))
                                        .text_color(move || theme().muted_foreground)
                                        .truncate(),
                                )
                                .child(when(
                                    move || workspace.git.get().is_some(),
                                    move || {
                                        view()
                                            .flex_none()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(3.0))
                                            .px(px(5.0))
                                            .py(px(1.0))
                                            .rounded(px(4.0))
                                            .border_1()
                                            .border_color(move || theme().sidebar_border)
                                            .text_color(move || theme().muted_foreground)
                                            .child(svg(ImageSrc::svg_markup(BRANCH_ICON)).w(px(10.0)).h(px(10.0)))
                                            .child(
                                                text(move || {
                                                    workspace
                                                        .git
                                                        .with(|git| {
                                                            git.as_ref().map(|c| c.label())
                                                        })
                                                        .unwrap_or_default()
                                                })
                                                .text_size(px(10.0))
                                                .text_color(move || theme().muted_foreground),
                                            )
                                    },
                                )),
                        ),
                )
                .child(
                    view()
                        .accessible(true)
                        .role(AccessibilityRole::Button)
                        .label(move || format!("{} {}", tr("New session in", "在此项目中新建会话："), name()))
                        .mt(px(7.0))
                        .w(px(20.0))
                        .h(px(20.0))
                        .rounded(px(5.0))
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .active(|s| s.opacity(0.6))
                        .hover(|s| s.bg(move || theme().sidebar_accent))
                        .transition_colors()
                        .on_press(move || store.new_session_in_workspace(workspace))
                        .child(
                            text("+")
                                .text_size(px(15.0))
                                .text_color(move || theme().muted_foreground),
                        ),
                ),
        )
        .child(when(
            move || !collapsed.get(),
            move || {
                view()
                    .w_full()
                    .pl(px(22.0))
                    .pr(px(6.0))
                    .pb(px(4.0))
                    .ml(px(8.0))
                    .border_l_1()
                    .border_l_color(move || theme().sidebar_border)
                    .child(each(
                        move || workspace.sessions.get(),
                        |entry: &SessionEntry| entry.id,
                        move |entry, _| session_row(store, workspace, entry.get()),
                    ))
            },
        ))
}

fn session_row(
    store: Store,
    workspace: WorkspaceModel,
    entry: SessionEntry,
) -> impl IntoElement {
    let model = entry.model;
    let selected = move || workspace.active.get() == Some(entry.id);
    let spinning = computed(move || {
        !model.attention.get()
            && matches!(model.meta.get().status, SessionStatus::Running)
    });
    let spin = motion();
    effect(move || {
        if spinning.get() && !reduce_motion() {
            spin.play(MotionPreset::Spin);
        } else {
            spin.reset();
        }
    });
    view()
        .group()
        .w_full()
        .h(px(31.0))
        .my(px(1.0))
        .px(px(8.0))
        .rounded(px(6.0))
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(move || {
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
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..AccessibilityState::default()
        })
        .flex_row()
        .items_center()
        .gap(px(7.0))
        .bg(move || {
            if selected() {
                theme().sidebar_accent
            } else if model.attention.get() {
                theme().primary.opacity(0.08)
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.bg(move || theme().sidebar_accent.opacity(0.7)))
        .transition_colors()
        .active(|s| s.opacity(0.7))
        .cursor_pointer()
        .on_press(move || store.select_in_workspace(workspace, entry.id))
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
                            SessionStatus::WaitingPermission => theme().destructive,
                            SessionStatus::Idle => theme().muted_foreground,
                        }
                    }
                }),
            ),
        )
        .child(
            text(move || model.meta.with(|meta| meta.title.clone()))
                .flex_1()
                .text_size(px(12.5))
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
            view()
                .accessible(true)
                .role(AccessibilityRole::Button)
                .label(move || {
                    format!(
                        "{} {}",
                        tr("Delete", "删除"),
                        model.meta.with(|meta| meta.title.clone())
                    )
                })
                .w(px(18.0))
                .h(px(18.0))
                .rounded(px(4.0))
                .items_center()
                .justify_center()
                .opacity(0.0)
                .group_hover(|s| s.opacity(1.0))
                .group_focus_within(|s| s.opacity(1.0))
                .transition_opacity()
                .active(|s| s.opacity(0.5))
                .hover(|s| s.bg(move || theme().muted))
                .cursor_pointer()
                .on_press(move || store.delete_session_in(workspace, entry.id))
                .child(
                    text("×")
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
}
