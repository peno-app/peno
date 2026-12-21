//! Left sidebar: collapsible workspace groups and their sessions.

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
    SessionEntry, SessionStatus, Store, WorkspaceIcon, WorkspaceModel, clamp_sidebar_width,
};

const FOLDER_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>"#;
const TERMINAL_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="4 17 10 11 4 5"/><line x1="12" x2="20" y1="19" y2="19"/></svg>"#;
const ROCKET_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4.5 16.5c-1.5 1.26-2 5-2 5s3.74-.5 5-2c.71-.84.7-2.13-.09-2.91a2.18 2.18 0 0 0-2.91-.09z"/><path d="m12 15-3-3a22 22 0 0 1 2-3.95A12.88 12.88 0 0 1 22 2c0 2.72-.78 7.5-6 11a22.35 22.35 0 0 1-4 2z"/><path d="M9 12H4s.55-3.03 2-4c1.62-1.08 5 0 5 0"/><path d="M12 15v5s3.03-.55 4-2c1.08-1.62 0-5 0-5"/></svg>"#;
const STAR_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"/></svg>"#;
const BOLT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 14a1 1 0 0 1-.78-1.63l9.9-10.2a.5.5 0 0 1 .86.46l-1.92 6.02A1 1 0 0 0 13 10h7a1 1 0 0 1 .78 1.63l-9.9 10.2a.5.5 0 0 1-.86-.46l1.92-6.02A1 1 0 0 0 11 14z"/></svg>"#;
const BOOK_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H20v20H6.5a2.5 2.5 0 0 1 0-5H20"/></svg>"#;
const CUBE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16Z"/><path d="m3.3 7 8.7 5 8.7-5"/><path d="M12 22V12"/></svg>"#;
const HEART_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z"/></svg>"#;
const MORE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="currentColor"><circle cx="5" cy="12" r="1.7"/><circle cx="12" cy="12" r="1.7"/><circle cx="19" cy="12" r="1.7"/></svg>"#;
const SETTINGS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/></svg>"#;
const SEARCH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>"#;
const COLLAPSE_ALL_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m7 20 5-5 5 5"/><path d="m7 4 5 5 5-5"/></svg>"#;

pub(crate) fn icon_sized(markup: &str, size: f32) -> impl IntoElement {
    svg(ImageSrc::svg_markup(markup))
        .flex_none()
        .w(px(size))
        .h(px(size))
}

fn icon(markup: &str) -> impl IntoElement {
    icon_sized(markup, 14.0)
}

fn icon_tooltip(label: impl Fn() -> String + 'static) -> impl IntoElement {
    view()
        .px(px(9.0))
        .py(px(6.0))
        .rounded(px(8.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.4))
        .bg(move || theme().card.opacity(0.96))
        .child(
            text(move || label())
                .text_size(px(11.5))
                .text_color(move || theme().foreground),
        )
}

pub(crate) fn builtin_icon_info(id: &str) -> (&'static str, &'static str, &'static str) {
    match id {
        "terminal" => ("Terminal", "终端", TERMINAL_ICON),
        "rocket" => ("Rocket", "火箭", ROCKET_ICON),
        "star" => ("Star", "星标", STAR_ICON),
        "bolt" => ("Bolt", "闪电", BOLT_ICON),
        "book" => ("Book", "文档", BOOK_ICON),
        "cube" => ("Cube", "立方体", CUBE_ICON),
        "heart" => ("Heart", "爱心", HEART_ICON),
        _ => ("Folder", "文件夹", FOLDER_ICON),
    }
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
                    || workspace
                        .sessions
                        .get()
                        .iter()
                        .any(|entry| entry.model.meta.get().title.to_lowercase().contains(&q))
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
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .px(px(11.0))
                        .py(px(7.0))
                        .rounded(px(12.0))
                        .border_curve(BorderCurve::Continuous)
                        .border_1()
                        .border_color(move || theme().sidebar_border.opacity(0.30))
                        .focus_within(|s| s.border_color(move || theme().primary.opacity(0.65)))
                        .bg(move || theme().sidebar_foreground.opacity(0.06))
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
                                    .w(px(16.0))
                                    .h(px(16.0))
                                    .rounded(px(4.0))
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
        } else {
            sessions
                .into_iter()
                .filter(|entry| entry.model.meta.get().title.to_lowercase().contains(&q))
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

fn workspace_more_menu(
    store: Store,
    workspace: WorkspaceModel,
    index: usize,
    menu_open: Signal<bool>,
    renaming: Signal<bool>,
    rename_draft: Signal<String>,
) -> impl IntoElement {
    let name = move || workspace_display_name(&workspace);
    menu()
        .open(move || menu_open.get())
        .on_open_change(move |event: &MenuEvent| {
            if let MenuEvent::OpenChange(open, _) = event {
                menu_open.set(*open);
                if *open {
                    renaming.set(false);
                }
            }
        })
        .placement(Placement::Bottom)
        .align(Align::End)
        .offset(Points(4.0))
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
        .flex_none()
        .trigger(
            button()
                .test_id(&format!("workspace-more-{index}"))
                .accessibility_label(move || {
                    Some(SharedString::from(format!(
                        "{} {}",
                        tr("More actions for", "更多操作："),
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
                .bg(move || {
                    if menu_open.get() {
                        theme().sidebar_foreground.opacity(0.08)
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .hover(|s| s.bg(move || theme().sidebar_foreground.opacity(0.08)))
                .cursor_pointer()
                .active(|s| s.opacity(0.6))
                .child(
                    view()
                        .text_color(move || theme().muted_foreground)
                        .child(icon_sized(MORE_ICON, 15.0)),
                ),
        )
        .child(workspace_menu_items(
            store,
            workspace,
            index,
            menu_open,
            renaming,
            rename_draft,
        ))
}

fn workspace_menu_items(
    store: Store,
    workspace: WorkspaceModel,
    index: usize,
    menu_open: Signal<bool>,
    renaming: Signal<bool>,
    rename_draft: Signal<String>,
) -> impl IntoElement {
    let (reveal_en, reveal_zh) = reveal_label_en_zh(try_os());
    view()
        .w_full()
        .flex_col()
        .gap(px(2.0))
        .child(
            style_menu_item(
                menu_item()
                    .test_id(&format!("workspace-menu-new-session-{index}"))
                    .on_select(move || {
                        menu_open.set(false);
                        store.new_session_in_workspace(workspace);
                    })
                    .child(menu_item_label("New session", "新建会话", false)),
            ),
        )
        .child(menu_divider())
        .child(
            style_menu_item(
                menu_item()
                    .test_id(&format!("workspace-menu-rename-{index}"))
                    .on_select(move || {
                        menu_open.set(false);
                        rename_draft.set(workspace_display_name(&workspace));
                        renaming.set(true);
                    })
                    .child(menu_item_label("Rename", "重命名", false)),
            ),
        )
        .child(
            style_menu_item(
                menu_item()
                    .test_id(&format!("workspace-menu-settings-{index}"))
                    .on_select(move || {
                        menu_open.set(false);
                        store.open_workspace_settings(workspace.id);
                    })
                    .child(menu_item_label("Workspace settings", "工作区设置", false)),
            ),
        )
        .child(menu_divider())
        .child(
            style_menu_item(
                menu_item()
                    .test_id(&format!("workspace-menu-reveal-{index}"))
                    .on_select(move || {
                        menu_open.set(false);
                        let path = workspace.path.get_untracked().to_string();
                        spawn(async move {
                            let _ = reveal_path(path).await;
                        });
                    })
                    .child(menu_item_label(reveal_en, reveal_zh, false)),
            ),
        )
}

fn menu_divider() -> impl IntoElement {
    menu_separator()
        .w_full()
        .h(px(1.0))
        .my(px(5.0))
        .bg(move || theme().border)
}

fn style_menu_item(item: MenuItemElement) -> MenuItemElement {
    item.w_full()
        .flex_row()
        .items_center()
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .hover(|s| s.bg(move || theme().foreground.opacity(0.06)))
        .transition_colors()
        .active(|s| s.opacity(0.65))
        .cursor_pointer()
}

fn menu_item_label(label_en: &'static str, label_zh: &'static str, destructive: bool) -> impl IntoElement {
    text(move || tr(label_en, label_zh))
        .text_size(px(13.0))
        .text_color(move || {
            if destructive {
                theme().destructive
            } else {
                theme().foreground
            }
        })
        .truncate()
}

fn workspace_inline_rename_editor(
    store: Store,
    workspace: WorkspaceModel,
    index: usize,
    renaming: Signal<bool>,
    draft: Signal<String>,
) -> impl IntoElement {
    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .child(
            input()
                .test_id("workspace-rename-input")
                .accessible(true)
                .role(AccessibilityRole::Textbox)
                .label(move || tr("Workspace name", "工作区名称"))
                .value(move || draft.get())
                .auto_focus(true)
                .select_text_on_focus(true)
                .max_length(80u32)
                .auto_capitalize(AutoCapitalize::None)
                .auto_correct(false)
                .text_size(px(13.5))
                .text_color(move || theme().foreground)
                .bg(move || theme().background)
                .flex_1()
                .min_w(px(0.0))
                .px(px(8.0))
                .py(px(5.0))
                .rounded(px(8.0))
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .border_color(move || theme().primary)
                .on_change(move |text: &str| draft.set(text.to_owned()))
                .on_submit(move |text: &str| {
                    store.rename_workspace(workspace.id, Some(text.to_owned()));
                    renaming.set(false);
                })
                .on_key_press(move |key: &str| {
                    if key == "Escape" {
                        renaming.set(false);
                    }
                }),
        )
        .child(session_rename_button(
            format!("workspace-rename-save-{index}"),
            "Save",
            "保存",
            "✓",
            true,
            move || {
                store.rename_workspace(workspace.id, Some(draft.get_untracked()));
                renaming.set(false);
            },
        ))
        .child(session_rename_button(
            format!("workspace-rename-cancel-{index}"),
            "Cancel",
            "取消",
            "×",
            false,
            move || renaming.set(false),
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

fn session_rename_editor(
    store: Store,
    workspace: WorkspaceModel,
    entry: SessionEntry,
    renaming: Signal<bool>,
    draft: Signal<String>,
) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap(px(3.0))
        .flex_1()
        .min_w(px(0.0))
        .child(
            input()
                .test_id(&format!("session-rename-input-{}", entry.id))
                .accessible(true)
                .role(AccessibilityRole::Textbox)
                .label(move || tr("Session name", "会话名称"))
                .value(move || draft.get())
                .auto_focus(true)
                .select_text_on_focus(true)
                .max_length(80u32)
                .auto_capitalize(AutoCapitalize::None)
                .auto_correct(false)
                .text_size(px(12.0))
                .text_color(move || theme().foreground)
                .bg(move || theme().background)
                .flex_1()
                .min_w(px(0.0))
                .px(px(6.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .border_1()
                .border_color(move || theme().primary)
                .on_change(move |text: &str| draft.set(text.to_owned()))
                .on_submit(move |text: &str| {
                    store.rename_session(workspace, entry.id, text.to_owned());
                    renaming.set(false);
                })
                .on_key_press(move |key: &str| {
                    if key == "Escape" {
                        renaming.set(false);
                    }
                }),
        )
        .child(session_rename_button(
            format!("session-rename-save-{}", entry.id),
            "Save session name",
            "保存会话名称",
            "✓",
            true,
            move || {
                store.rename_session(workspace, entry.id, draft.get_untracked());
                renaming.set(false);
            },
        ))
        .child(session_rename_button(
            format!("session-rename-cancel-{}", entry.id),
            "Cancel renaming",
            "取消重命名",
            "×",
            false,
            move || renaming.set(false),
        ))
}

fn session_rename_button(
    test_id: String,
    label_en: &'static str,
    label_zh: &'static str,
    glyph: &'static str,
    primary: bool,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .test_id(&test_id)
        .accessibility_label(move || Some(SharedString::from(tr(label_en, label_zh))))
        .w(px(20.0))
        .h(px(20.0))
        .rounded(px(5.0))
        .items_center()
        .justify_center()
        .bg(move || {
            if primary {
                theme().primary
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.opacity(0.85))
        .transition_colors()
        .active(|s| s.opacity(0.6))
        .cursor_pointer()
        .on_press(move || on_press())
        .child(
            text(glyph)
                .text_size(px(12.0))
                .text_color(move || {
                    if primary {
                        theme().primary_foreground
                    } else {
                        theme().muted_foreground
                    }
                }),
        )
}

fn session_actions_menu(
    store: Store,
    workspace: WorkspaceModel,
    entry: SessionEntry,
    menu_open: Signal<bool>,
    renaming: Signal<bool>,
    rename_draft: Signal<String>,
) -> impl IntoElement {
    let model = entry.model;
    menu()
        .open(move || menu_open.get())
        .on_open_change(move |event: &MenuEvent| {
            if let MenuEvent::OpenChange(open, _) = event {
                menu_open.set(*open);
            }
        })
        .placement(Placement::Bottom)
        .align(Align::End)
        .offset(Points(4.0))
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
        .flex_none()
        .trigger(
            button()
                .test_id(&format!("session-more-{}", entry.id))
                .accessibility_label(move || {
                    Some(SharedString::from(format!(
                        "{} {}",
                        tr("Session actions for", "会话操作："),
                        model.meta.with(|meta| meta.title.clone())
                    )))
                })
                .w(px(24.0))
                .h(px(24.0))
                .rounded(px(6.0))
                .items_center()
                .justify_center()
                .opacity(0.0)
                .group_hover(|s| s.opacity(1.0))
                .group_focus_within(|s| s.opacity(1.0))
                .transition_opacity()
                .bg(move || {
                    if menu_open.get() {
                        theme().muted
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .active(|s| s.opacity(0.5))
                .hover(|s| s.bg(move || theme().muted))
                .cursor_pointer()
                .child(
                    view()
                        .text_color(move || theme().muted_foreground)
                        .child(icon_sized(MORE_ICON, 13.0)),
                ),
        )
        .child(session_menu_items(
            store,
            workspace,
            entry,
            menu_open,
            renaming,
            rename_draft,
        ))
}

fn session_menu_items(
    store: Store,
    workspace: WorkspaceModel,
    entry: SessionEntry,
    menu_open: Signal<bool>,
    renaming: Signal<bool>,
    rename_draft: Signal<String>,
) -> impl IntoElement {
    let model = entry.model;
    view()
        .w_full()
        .flex_col()
        .gap(px(2.0))
        .child(
            style_menu_item(
                menu_item()
                    .test_id(&format!("session-menu-rename-{}", entry.id))
                    .on_select(move || {
                        menu_open.set(false);
                        rename_draft.set(model.meta.with_untracked(|meta| meta.title.clone()));
                        renaming.set(true);
                    })
                    .child(menu_item_label("Rename session", "重命名会话", false)),
            ),
        )
        .child(
            style_menu_item(
                menu_item()
                    .test_id(&format!("session-menu-regenerate-{}", entry.id))
                    .disabled(move || model.title_pending.get())
                    .opacity(move || if model.title_pending.get() { 0.55_f32 } else { 1.0_f32 })
                    .on_select(move || {
                        if model.title_pending.get_untracked() {
                            return;
                        }
                        menu_open.set(false);
                        store.regenerate_session_title(workspace, entry.id);
                    })
                    .child(
                        text(move || {
                            if model.title_pending.get() {
                                tr("Generating title…", "正在生成标题…")
                            } else {
                                tr("Regenerate title", "重新生成标题")
                            }
                        })
                        .text_size(px(13.0))
                        .text_color(move || theme().sidebar_foreground)
                        .truncate(),
                    ),
            ),
        )
        .child(when(
            move || model.meta.with(|meta| meta.session_id.is_some()),
            move || {
                style_menu_item(
                    menu_item()
                        .test_id(&format!("session-menu-copy-id-{}", entry.id))
                        .on_select(move || {
                            menu_open.set(false);
                            if let Some(id) =
                                model.meta.with_untracked(|meta| meta.session_id.clone())
                            {
                                let _ = set_clipboard_text(id);
                            }
                        })
                        .child(menu_item_label("Copy session ID", "复制会话 ID", false)),
                )
            },
        ))
        .child(
            style_menu_item(
                menu_item()
                    .test_id(&format!("session-menu-delete-{}", entry.id))
                    .destructive(true)
                    .on_select(move || {
                        menu_open.set(false);
                        store.delete_session_in(workspace, entry.id);
                    })
                    .child(menu_item_label("Delete session", "删除会话", true)),
            ),
        )
}
