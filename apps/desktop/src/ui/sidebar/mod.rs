//! Left sidebar: collapsible workspace groups and their sessions.

mod icons;
mod menus;
mod rename;

pub(crate) use icons::{builtin_icon_info, icon_sized};
use icons::{
    COLLAPSE_ALL_ICON, COPY_ICON, FOLDER_ICON, FOLDER_OPEN_ICON, MORE_ICON, PENCIL_ICON, PLUS_ICON,
    REFRESH_ICON, SEARCH_ICON, SETTINGS_ICON, TRASH_ICON, icon, icon_tooltip,
};
use menus::{session_actions_menu, session_menu_items, workspace_menu_items, workspace_more_menu};
use rename::{session_rename_editor, workspace_inline_rename_editor};

use nsh_base::theme;
use nsh_base::{
    ContextMenuEvents, HandleEdge, MenuEvent, MenuItemElement, button, context_menu, menu,
    menu_item, menu_separator, resize_handle, tooltip,
};
use nsh_core::element::desktop::title_bar;
use nsh_core::element::{ImageSrc, Align, Placement, Points, input, svg};
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

use crate::i18n::{reveal_label_en_zh, tr};
use crate::state::{
    SessionEntry, SessionModel, SessionStatus, Store, WorkspaceIcon, WorkspaceModel,
    clamp_sidebar_width,
};

/// Sessions shown in the sidebar: archived rows are hidden, and an empty
/// new-session draft stays out of the list until something is typed.
fn session_visible(model: SessionModel) -> bool {
    let (archived, draft) = model.meta.with(|meta| (meta.archived, meta.draft));
    !archived && (!draft || !model.draft.with(|draft| draft.is_empty()))
}

pub fn sidebar(store: Store) -> impl IntoElement {
    let workspaces = store.workspaces_signal();
    let width = store.sidebar_width_signal();
    let drag_start = signal(width.get_untracked());
    let drag_width = signal(None::<f32>);
    let current_width = move || drag_width.get().unwrap_or_else(|| width.get());
    let query = signal(String::new());
    let search_ref = element_ref();
    effect(move || {
        if store.sidebar_search_focus_request_signal().get() {
            store.clear_sidebar_search_focus_request();
            search_ref.focus();
        }
    });
    let filtered = computed(move || {
        let q = query.get().trim().to_lowercase();
        workspaces
            .get()
            .into_iter()
            .enumerate()
            .filter_map(|(index, workspace)| {
                if q.is_empty()
                    || workspace_matches_query(&workspace, &q)
                    || workspace.sessions.get().iter().any(|entry| {
                        session_visible(entry.model)
                            && entry.model.meta.get().title.to_lowercase().contains(&q)
                    })
                {
                    Some((workspace, index))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
    });
    let any_expanded = computed(move || {
        store
            .workspaces_signal()
            .get()
            .iter()
            .any(|workspace| !workspace.collapsed.get())
    });
    view()
        .test_id("sidebar")
        .relative()
        .w(move || px(current_width()))
        .h_full()
        .flex_none()
        .flex_col()
        .bg(move || theme().sidebar)
        .border_r_1()
        .border_r_color(move || theme().sidebar_border.opacity(0.55))
        .child(
            view()
                .flex_none()
                .h(px(48.0))
                .pl(move || title_bar().left + px(10.0))
                .pr(px(12.0))
                .flex_row()
                .items_center()
                .justify_end()
                .window_drag(true)
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(when(
                            move || !workspaces.get().is_empty(),
                            move || {
                                button()
                                    .test_id("collapse-all-workspaces")
                                    .accessibility_label(move || {
                                        Some(SharedString::from(if any_expanded.get() {
                                            tr("Collapse all", "折叠全部")
                                        } else {
                                            tr("Expand all", "展开全部")
                                        }))
                                    })
                                    .w(px(30.0))
                                    .h(px(30.0))
                                    .rounded(px(9.0))
                                    .border_curve(BorderCurve::Continuous)
                                    .items_center()
                                    .justify_center()
                                    .hover(|s| s.bg(move || theme().sidebar_foreground.opacity(0.06)))
                                    .transition_colors()
                                    .active(|s| s.opacity(0.6))
                                    .cursor_pointer()
                                    .tooltip(tooltip().child(icon_tooltip(move || {
                                        if any_expanded.get() {
                                            tr("Collapse all workspaces", "折叠全部工作区")
                                        } else {
                                            tr("Expand all workspaces", "展开全部工作区")
                                        }
                                    })))
                                    .on_press(move || {
                                        store.set_all_workspaces_collapsed(
                                            any_expanded.get_untracked(),
                                        );
                                    })
                                    .child(collapse_all_icon(any_expanded))
                            },
                        ))
                        .child(
                            button()
                                .test_id("open-folder")
                                .accessibility_label(move || {
                                    Some(SharedString::from(tr("Open Folder", "打开文件夹")))
                                })
                                .w(px(30.0))
                                .h(px(30.0))
                                .rounded(px(9.0))
                                .border_curve(BorderCurve::Continuous)
                                .items_center()
                                .justify_center()
                                .hover(|s| s.bg(move || theme().sidebar_foreground.opacity(0.06)))
                                .transition_colors()
                                .active(|s| s.opacity(0.6))
                                .cursor_pointer()
                                .tooltip(tooltip().child(icon_tooltip(move || {
                                    tr("Open Folder", "打开文件夹")
                                })))
                                .on_press(move || store.open_folder_dialog())
                                .child(
                                    view()
                                        .text_color(move || theme().muted_foreground)
                                        .child(icon_sized(FOLDER_ICON, 16.0)),
                                ),
                        )
                        .child(
                            button()
                                .test_id("settings-open")
                                .accessibility_label(move || {
                                    Some(SharedString::from(tr("Settings", "设置")))
                                })
                                .w(px(30.0))
                                .h(px(30.0))
                                .rounded(px(9.0))
                                .border_curve(BorderCurve::Continuous)
                                .items_center()
                                .justify_center()
                                .hover(|s| s.bg(move || theme().sidebar_foreground.opacity(0.06)))
                                .transition_colors()
                                .active(|s| s.opacity(0.6))
                                .cursor_pointer()
                                .tooltip(tooltip().child(icon_tooltip(move || {
                                    tr("Settings", "设置")
                                })))
                                .on_press(move || store.toggle_settings())
                                .child(
                                    view()
                                        .text_color(move || theme().muted_foreground)
                                        .child(icon_sized(SETTINGS_ICON, 16.0)),
                                ),
                        ),
                ),
        )
        .child(
            view()
                .flex_none()
                .px(px(12.0))
                .pb(px(12.0))
                .pt(px(2.0))
                .child(
                    view()
                        .test_id("sidebar-search-card")
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .px(px(11.0))
                        .py(px(8.0))
                        .rounded(px(12.0))
                        .border_curve(BorderCurve::Continuous)
                        .border_1()
                        .border_color(move || theme().sidebar_border.opacity(0.30))
                        .focus_within(|s| s.border_color(move || theme().primary.opacity(0.65)))
                        .bg(move || theme().sidebar_foreground.opacity(0.06))
                        .cursor(Cursor::Text)
                        .on_press(move || search_ref.focus())
                        .child(
                            view()
                                .text_color(move || theme().muted_foreground)
                                .child(icon_sized(SEARCH_ICON, 15.0)),
                        )
                        .child(
                            input()
                                .test_id("sidebar-search")
                                .element_ref(&search_ref)
                                .accessible(true)
                                .role(AccessibilityRole::Search)
                                .label(move || {
                                    tr("Search workspaces and sessions", "搜索工作区和会话")
                                })
                                .placeholder(move || {
                                    tr("Search workspaces or sessions…", "搜索工作区或会话…")
                                })
                                .placeholder_color(move || nsh_core::element::color(theme().muted_foreground))
                                .value(move || query.get())
                                .auto_capitalize(AutoCapitalize::None)
                                .auto_correct(false)
                                .text_size(px(12.5))
                                .text_color(move || theme().sidebar_foreground)
                                .bg(AdaptiveColor::TRANSPARENT)
                                .flex_1()
                                .min_w(px(0.0))
                                .on_change(move |text: &str| query.set(text.to_owned()))
                                .on_key_press(move |key: &str| {
                                    if key == "Escape" {
                                        query.set(String::new());
                                    }
                                }),
                        )
                        .child(when(
                            move || !query.get().is_empty(),
                            move || {
                                button()
                                    .test_id("sidebar-search-clear")
                                    .accessibility_label(move || {
                                        Some(SharedString::from(tr("Clear search", "清除搜索")))
                                    })
                                    .w(px(22.0))
                                    .h(px(22.0))
                                    .rounded(px(6.0))
                                    .items_center()
                                    .justify_center()
                                    .hover(|s| s.bg(move || theme().sidebar_foreground.opacity(0.06)))
                                    .cursor_pointer()
                                    .on_press(move || query.set(String::new()))
                                    .child(
                                        text("×")
                                            .text_size(px(13.0))
                                            .text_color(move || theme().muted_foreground),
                                    )
                            },
                        )),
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
                    ),
                )
                .child(when(
                    move || !workspaces.get().is_empty() && filtered.get().is_empty(),
                    move || sidebar_search_empty(query),
                ))
                .child(each(
                    filtered,
                    |(workspace, _)| workspace.id,
                    move |item, _| {
                        let (workspace, index) = item.get();
                        workspace_block(store, workspace, index, query)
                    },
                )),
        )
        .child(
            resize_handle()
                .axis(Axis::Horizontal)
                .edge(HandleEdge::Trailing)
                .accessibility_label(move || {
                    Some(SharedString::from(tr("Resize sidebar", "调整侧边栏宽度")))
                })
                .on_drag_start(move || {
                    drag_start.set(width.get_untracked());
                })
                .on_drag_move(move |offset: &Points| {
                    drag_width.set(Some(clamp_sidebar_width(
                        drag_start.get_untracked() + offset.0,
                    )));
                })
                .on_drag_end(move |offset: &Points| {
                    let next = clamp_sidebar_width(
                        drag_start.get_untracked() + offset.0,
                    );
                    drag_width.set(None);
                    store.set_sidebar_width(next);
                })
                .child(
                    view()
                        .test_id("sidebar-resize-handle")
                        .w(px(3.0))
                        .h_full()
                        .bg(move || theme().primary.opacity(0.0))
                        .group_hover(|s| s.bg(move || theme().primary.opacity(0.55)))
                        .group_active(|s| s.bg(move || theme().primary.opacity(0.9)))
                        .transition_colors(),
                ),
        )
}

fn workspace_folder_name(workspace: &WorkspaceModel) -> String {
    let path = workspace.path.get();
    std::path::Path::new(path.as_ref())
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

pub(crate) fn workspace_display_name(workspace: &WorkspaceModel) -> String {
    workspace
        .name
        .get()
        .filter(|name| !name.is_empty())
        .map(|name| name.to_string())
        .unwrap_or_else(|| workspace_folder_name(workspace))
}

fn workspace_matches_query(workspace: &WorkspaceModel, query: &str) -> bool {
    workspace_display_name(workspace).to_lowercase().contains(query)
        || workspace
            .path
            .get()
            .to_string()
            .to_lowercase()
            .contains(query)
}

fn sidebar_search_empty(query: Signal<String>) -> impl IntoElement {
    view()
        .test_id("sidebar-search-empty")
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
                .bg(move || theme().sidebar_foreground.opacity(0.07))
                .items_center()
                .justify_center()
                .text_color(move || theme().muted_foreground)
                .child(icon(SEARCH_ICON)),
        )
        .child(
            text(move || tr("No matches", "没有匹配的结果"))
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().sidebar_foreground),
        )
        .child(
            text(move || {
                tr(
                    "Try another workspace, session or path.",
                    "试试其他工作区、会话或路径。",
                )
            })
            .text_size(px(12.0))
            .text_color(move || theme().muted_foreground)
            .text_center(),
        )
        .child(
            button()
                .test_id("sidebar-search-empty-clear")
                .accessibility_label(move || {
                    Some(SharedString::from(tr("Clear search", "清除搜索")))
                })
                .mt(px(2.0))
                .px(px(10.0))
                .py(px(5.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(move || theme().sidebar_border)
                .hover(|s| s.bg(move || theme().sidebar_foreground.opacity(0.06)))
                .transition_colors()
                .cursor_pointer()
                .on_press(move || query.set(String::new()))
                .child(
                    text(move || tr("Clear search", "清除搜索"))
                        .text_size(px(11.5))
                        .text_color(move || theme().sidebar_foreground),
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
                .bg(move || theme().sidebar_foreground.opacity(0.07))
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
    view()
        .w(px(10.0))
        .h(px(10.0))
        .items_center()
        .justify_center()
        .child(
            text("▾")
                .text_size(px(10.0))
                .text_color(move || theme().muted_foreground)
                .bind_rotate(&angle),
        )
}

/// The header's collapse-all button icon (chevrons pointing inward);
/// rotated 180° it becomes the expand-all icon (chevrons pointing outward),
/// following whether any workspace is expanded.
fn collapse_all_icon(any_expanded: Memo<bool>) -> impl IntoElement {
    let angle = animated_value(if any_expanded.get_untracked() {
        0.0
    } else {
        180.0
    });
    effect(move || {
        let target = if any_expanded.get() { 0.0 } else { 180.0 };
        if reduce_motion() {
            angle.set(target);
        } else {
            let _ = angle.timing(target, 140.0, Easing::EaseOut);
        }
    });
    view()
        .w(px(16.0))
        .h(px(16.0))
        .items_center()
        .justify_center()
        .text_color(move || theme().muted_foreground)
        .bind_rotate(&angle)
        .child(icon_sized(COLLAPSE_ALL_ICON, 16.0))
}

fn workspace_block(
    store: Store,
    workspace: WorkspaceModel,
    index: usize,
    query: Signal<String>,
) -> impl IntoElement {
    let collapsed = workspace.collapsed;
    let menu_open = signal(false);
    let context_open = signal(false);
    let renaming = signal(false);
    let rename_draft = signal(String::new());
    let name = move || workspace_display_name(&workspace);
    let attention_count = computed(move || {
        workspace
            .sessions
            .get()
            .iter()
            .filter(|entry| {
                entry.model.attention.get()
                    || matches!(
                        entry.model.meta.get().status,
                        SessionStatus::WaitingPermission
                    )
            })
            .count()
    });
    let running_count = computed(move || {
        workspace
            .sessions
            .get()
            .iter()
            .filter(|entry| {
                !entry.model.attention.get()
                    && matches!(entry.model.meta.get().status, SessionStatus::Running)
            })
            .count()
    });
    let filtered_sessions = computed(move || {
        let q = query.get().trim().to_lowercase();
        let sessions = workspace.sessions.get();
        if q.is_empty() || workspace_matches_query(&workspace, &q) {
            sessions
                .into_iter()
                .filter(|entry| session_visible(entry.model))
                .collect()
        } else {
            sessions
                .into_iter()
                .filter(|entry| {
                    session_visible(entry.model)
                        && entry.model.meta.get().title.to_lowercase().contains(&q)
                })
                .collect()
        }
    });
    let block = view()
        .w_full()
        .flex_col()
        .py(px(4.0))
        .child(
            view()
                .w_full()
                .px(px(8.0))
                .pt(px(2.0))
                .child(
                    view()
                        .group()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap(px(2.0))
                        .px(px(4.0))
                        .rounded(px(12.0))
                        .border_curve(BorderCurve::Continuous)
                        .hover(|s| s.bg(move || theme().sidebar_foreground.opacity(0.08)))
                        .transition_colors()
                        .child(
                            button()
                                .test_id(&format!("workspace-toggle-{index}"))
                                .expanded(move || Some(!collapsed.get()))
                                .accessibility_label(move || {
                                    Some(SharedString::from(if collapsed.get() {
                                        format!("{} {}", tr("Expand", "展开"), name())
                                    } else {
                                        format!("{} {}", tr("Collapse", "折叠"), name())
                                    }))
                                })
                                .flex_1()
                                .min_w(px(0.0))
                                .flex_row()
                                .items_center()
                                .gap(px(9.0))
                                .px(px(10.0))
                                .py(px(11.0))
                                .cursor_pointer()
                                .active(|s| s.opacity(0.7))
                                .on_press(move || {
                                    if renaming.get_untracked() {
                                        return;
                                    }
                                    store.set_workspace_collapsed(
                                        workspace.id,
                                        !collapsed.get_untracked(),
                                    );
                                })
                                .child(folder_chevron(collapsed))
                                .child(
                                    view()
                                        .text_color(move || theme().sidebar_foreground)
                                        .child(dynamic(move || match workspace.icon.get() {
                                            WorkspaceIcon::BuiltIn(id) => {
                                                icon_sized(builtin_icon_info(&id).2, 18.0)
                                                    .into_element()
                                            }
                                            WorkspaceIcon::Image(path) => view()
                                                .w(px(18.0))
                                                .h(px(18.0))
                                                .rounded(px(5.0))
                                                .overflow_hidden()
                                                .child(image(path).w(px(18.0)).h(px(18.0)))
                                                .into_element(),
                                            WorkspaceIcon::None => {
                                                icon_sized(FOLDER_ICON, 18.0).into_element()
                                            }
                                        })),
                                )
                                .child(when(
                                    move || renaming.get(),
                                    move || {
                                        workspace_inline_rename_editor(
                                            store,
                                            workspace,
                                            index,
                                            renaming,
                                            rename_draft,
                                        )
                                    },
                                ))
                                .child(when(move || !renaming.get(), move || {
                                    view()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .flex_row()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            text(name)
                                                .flex_1()
                                                .text_size(px(14.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(move || theme().sidebar_foreground)
                                                .truncate(),
                                        )
                                        .child(when(
                                            move || attention_count.get() > 0,
                                            move || {
                                                view()
                                                    .test_id(&format!("workspace-attention-{index}"))
                                                    .accessible(true)
                                                    .role(AccessibilityRole::Status)
                                                    .label(move || {
                                                        format!(
                                                            "{} {}",
                                                            attention_count.get(),
                                                            tr("sessions need attention", "个会话待处理")
                                                        )
                                                    })
                                                    .flex_none()
                                                    .px(px(6.0))
                                                    .py(px(2.0))
                                                    .rounded(px(9.0))
                                                    .bg(move || theme().primary.opacity(0.12))
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(3.0))
                                                    .child(
                                                        text("●")
                                                            .text_size(px(8.0))
                                                            .text_color(move || theme().primary),
                                                    )
                                                    .child(
                                                        text(move || attention_count.get().to_string())
                                                            .text_size(px(10.0))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(move || theme().primary),
                                                    )
                                            },
                                        ))
                                        .child(when(
                                            move || {
                                                attention_count.get() == 0 && running_count.get() > 0
                                            },
                                            move || {
                                                view()
                                                    .test_id(&format!("workspace-running-{index}"))
                                                    .accessible(true)
                                                    .role(AccessibilityRole::Status)
                                                    .label(move || {
                                                        format!(
                                                            "{} {}",
                                                            running_count.get(),
                                                            tr("sessions running", "个会话运行中")
                                                        )
                                                    })
                                                    .flex_none()
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(3.0))
                                                    .child(
                                                        text("◐")
                                                            .text_size(px(10.0))
                                                            .text_color(move || theme().primary),
                                                    )
                                                    .child(
                                                        text(move || running_count.get().to_string())
                                                            .text_size(px(10.0))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(move || theme().primary),
                                                    )
                                            },
                                        ))
                                }))
                        )
                        .child(when(move || !renaming.get(), move || {
                            view()
                                .flex_none()
                                .flex_row()
                                .items_center()
                                .gap(px(2.0))
                        .child(workspace_more_menu(
                            store,
                            workspace,
                            index,
                            menu_open,
                            renaming,
                            rename_draft,
                        ))
                        .child(
                            button()
                                .test_id(&format!("workspace-new-session-{index}"))
                                .accessibility_label(move || {
                                    Some(SharedString::from(format!(
                                        "{} {}",
                                        tr("New session in", "在此项目中新建会话："),
                                        name()
                                    )))
                                })
                                .w(px(28.0))
                                .h(px(28.0))
                                .rounded(px(8.0))
                                .items_center()
                                .justify_center()
                                .opacity(0.0)
                                .group_hover(|s| s.opacity(1.0))
                                .group_focus_within(|s| s.opacity(1.0))
                                .transition_opacity()
                                .cursor_pointer()
                                .active(|s| s.opacity(0.6))
                                .hover(|s| s.bg(move || theme().sidebar_foreground.opacity(0.08)))
                                .on_press(move || store.new_session_in_workspace(workspace))
                                .child(
                                    text("+")
                                        .text_size(px(17.0))
                                        .text_color(move || theme().muted_foreground),
                                ),
                        )
                        }))
                ),
        )
        .child(when(
            move || !collapsed.get(),
            move || {
                view()
                    .pl(px(11.0))
                    .pb(px(8.0))
                    .pt(px(2.0))
                    .ml(px(27.0))
                    .mr(px(10.0))
                    .border_l_1()
                    .border_l_color(move || theme().sidebar_border.opacity(0.6))
                    .child(each(
                        filtered_sessions,
                        |entry: &SessionEntry| entry.id,
                        move |entry, _| session_row(store, workspace, entry.get(), index),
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
            s.w(px(210.0))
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
        .trigger(block)
        .child(workspace_menu_items(
            store,
            workspace,
            index,
            context_open,
            renaming,
            rename_draft,
        ))
}

fn session_row(
    store: Store,
    workspace: WorkspaceModel,
    entry: SessionEntry,
    workspace_index: usize,
) -> impl IntoElement {
    let model = entry.model;
    let active_workspace = store.active_workspace_index_signal();
    let selected = move || {
        active_workspace.get() == Some(workspace_index)
            && workspace.active.get() == Some(entry.id)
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
    let row = button()
        .group()
        .w_full()
        .h(px(36.0))
        .my(px(2.0))
        .px(px(10.0))
        .rounded(px(12.0))
        .border_curve(BorderCurve::Continuous)
        .selected(move || selected())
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
        .gap(px(8.0))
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
        .child(when(move || renaming.get(), move || {
            session_rename_editor(store, workspace, entry, renaming, rename_draft)
        }))
        .child(when(move || !renaming.get(), move || {
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .flex_1()
                .min_w(px(0.0))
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
        }));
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

fn format_relative_time(timestamp_ms: u64) -> String {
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
