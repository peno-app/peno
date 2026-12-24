//! Left sidebar: collapsible workspace groups and their sessions.

mod bots;
mod empty;
mod icons;
mod menus;
mod rename;
mod session;
mod workspace;

use empty::{collapse_all_icon, sidebar_hint, sidebar_search_empty};
use icons::{CLOCK_ICON, PLUS_ICON, SEARCH_ICON, SETTINGS_ICON, icon_tooltip};
pub(crate) use icons::{builtin_icon_info, icon_sized};
use workspace::workspace_block;

use nsh_base::theme;
use nsh_base::{HandleEdge, button, resize_handle, tooltip};
use nsh_core::element::desktop::title_bar;
use nsh_core::element::input;
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

use super::controls::USAGE_ICON;
use crate::i18n::tr;
use crate::state::{SessionEntry, SessionModel, Store, WorkspaceModel, clamp_sidebar_width};

/// Shared leading-icon column for sidebar item rows: Bot avatars, workspace
/// icons and session status dots all center in this column, and titles start
/// after [`ITEM_CONTENT_GAP`] so every list lines up on one vertical axis.
pub(super) const ITEM_LEAD_COLUMN_LEFT: f32 = 40.0;
pub(super) const ITEM_LEAD_COLUMN_WIDTH: f32 = 20.0;
pub(super) const ITEM_CONTENT_GAP: f32 = 8.0;
/// Inset of the workspace tree guide line from the sidebar edge.
pub(super) const WORKSPACE_TREE_GUIDE_LEFT: f32 = 27.0;

/// Sessions shown in the sidebar: archived rows are hidden, and an empty
/// new-session draft stays out of the list until something is typed.
fn session_visible(model: SessionModel) -> bool {
    let (archived, draft, is_bot) = model
        .meta
        .with(|meta| (meta.archived, meta.draft, meta.bot_id.is_some()));
    !archived && !is_bot && (!draft || !model.draft.with(|draft| draft.is_empty()))
}

fn usage_entry(store: Store) -> impl IntoElement {
    view().w_full().child(
        button()
            .test_id("usage-open")
            .accessibility_label(move || Some(SharedString::from(tr("Usage", "用量"))))
            .w_full()
            .h(px(34.0))
            .flex_row()
            .items_center()
            .gap(px(9.0))
            .px(px(11.0))
            .rounded(px(11.0))
            .border_curve(BorderCurve::Continuous)
            .selected(move || store.usage_open_signal().get())
            .bg(move || {
                if store.usage_open_signal().get() {
                    theme().sidebar_foreground.opacity(0.09)
                } else {
                    AdaptiveColor::TRANSPARENT
                }
            })
            .hover(|s| s.bg(move || theme().sidebar_foreground.opacity(0.06)))
            .active(|s| s.opacity(0.65))
            .transition_colors()
            .cursor_pointer()
            .on_press(move || store.toggle_usage())
            .child(
                view()
                    .text_color(move || {
                        if store.usage_open_signal().get() {
                            theme().sidebar_foreground
                        } else {
                            theme().muted_foreground
                        }
                    })
                    .child(icon_sized(USAGE_ICON, 15.0)),
            )
            .child(
                text(move || tr("Usage", "用量"))
                    .flex_1()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || {
                        if store.usage_open_signal().get() {
                            theme().sidebar_foreground
                        } else {
                            theme().sidebar_foreground.opacity(0.82)
                        }
                    }),
            )
            .child(
                text(
                    move || match super::usage::headline_percent(&store.quotas_signal().get()) {
                        Some(pct) => format!("{pct}%"),
                        None => String::new(),
                    },
                )
                .text_size(px(11.0))
                .text_color(move || {
                    match super::usage::headline_percent(&store.quotas_signal().get()) {
                        Some(pct) if pct >= 90 => theme().destructive,
                        Some(pct) if pct >= 70 => theme().chart_2,
                        _ => theme().muted_foreground,
                    }
                }),
            ),
    )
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
    let has_visible_workspaces = computed(move || {
        workspaces
            .get()
            .iter()
            .any(|workspace| workspace.bot_owner.is_none())
    });
    let filtered = computed(move || {
        let q = query.get().trim().to_lowercase();
        workspaces
            .get()
            .into_iter()
            .enumerate()
            .filter_map(|(index, workspace)| {
                if workspace.bot_owner.is_some() {
                    return None;
                }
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
            .filter(|workspace| workspace.bot_owner.is_none())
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
                            move || has_visible_workspaces.get(),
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
                                    .hover(|s| {
                                        s.bg(move || theme().sidebar_foreground.opacity(0.06))
                                    })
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
                                .tooltip(
                                    tooltip().child(icon_tooltip(move || tr("Settings", "设置"))),
                                )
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
                                    tr(
                                        "Search bots, workspaces and sessions",
                                        "搜索 Bot、工作区或会话",
                                    )
                                })
                                .placeholder(move || {
                                    tr(
                                        "Search bots, workspaces or sessions…",
                                        "搜索 Bot、工作区或会话…",
                                    )
                                })
                                .placeholder_color(move || {
                                    nsh_core::element::color(theme().muted_foreground)
                                })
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
                                    .hover(|s| {
                                        s.bg(move || theme().sidebar_foreground.opacity(0.06))
                                    })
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
            view()
                .flex_none()
                .px(px(12.0))
                .pb(px(8.0))
                .flex_col()
                .gap(px(2.0))
                .child(usage_entry(store))
                .child(
                    button()
                        .test_id("automations-open")
                        .accessibility_label(move || {
                            Some(SharedString::from(tr("Automations", "定时任务")))
                        })
                        .w_full()
                        .h(px(34.0))
                        .flex_row()
                        .items_center()
                        .gap(px(9.0))
                        .px(px(11.0))
                        .rounded(px(11.0))
                        .border_curve(BorderCurve::Continuous)
                        .selected(move || store.automations_open_signal().get())
                        .bg(move || {
                            if store.automations_open_signal().get() {
                                theme().sidebar_foreground.opacity(0.09)
                            } else {
                                AdaptiveColor::TRANSPARENT
                            }
                        })
                        .hover(|s| s.bg(move || theme().sidebar_foreground.opacity(0.06)))
                        .active(|s| s.opacity(0.65))
                        .transition_colors()
                        .cursor_pointer()
                        .on_press(move || store.open_automations())
                        .child(
                            view()
                                .text_color(move || {
                                    if store.automations_open_signal().get() {
                                        theme().sidebar_foreground
                                    } else {
                                        theme().muted_foreground
                                    }
                                })
                                .child(icon_sized(CLOCK_ICON, 15.0)),
                        )
                        .child(
                            text(move || tr("Automations", "定时任务"))
                                .flex_1()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || {
                                    if store.automations_open_signal().get() {
                                        theme().sidebar_foreground
                                    } else {
                                        theme().sidebar_foreground.opacity(0.82)
                                    }
                                }),
                        )
                        .child(
                            text(move || {
                                let count = store
                                    .automations_signal()
                                    .get()
                                    .into_iter()
                                    .filter(|automation| automation.enabled)
                                    .count();
                                if count == 0 {
                                    String::new()
                                } else {
                                    count.to_string()
                                }
                            })
                            .text_size(px(11.0))
                            .text_color(move || theme().muted_foreground),
                        ),
                ),
        )
        .child(
            scroll()
                .flex_1()
                .w_full()
                .child(bots::bots_section(store, query))
                .child(
                    view()
                        .test_id("workspaces-section")
                        .w_full()
                        .flex_col()
                        .pt(px(4.0))
                        .child(section_header(
                            move || tr("Workspaces", "工作区").to_owned(),
                            section_action_button(
                                "open-folder",
                                "Open Folder",
                                "打开文件夹",
                                move || store.open_folder_dialog(),
                            ),
                        ))
                        .child(when(move || !has_visible_workspaces.get(), sidebar_hint))
                        .child(each(
                            filtered,
                            |(workspace, _)| workspace.id,
                            move |item, _| {
                                let (workspace, index) = item.get();
                                workspace_block(store, workspace, index, query)
                            },
                        )),
                )
                .child(when(
                    move || {
                        let q = query.get().trim().to_lowercase();
                        has_visible_workspaces.get()
                            && filtered.get().is_empty()
                            && !store
                                .bots_signal()
                                .get()
                                .iter()
                                .any(|bot| q.is_empty() || bots::bot_matches_query(store, bot, &q))
                    },
                    move || sidebar_search_empty(query),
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
                    let next = clamp_sidebar_width(drag_start.get_untracked() + offset.0);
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

pub(super) fn section_header(
    title: impl Fn() -> String + 'static,
    action: impl IntoElement,
) -> impl IntoElement {
    view()
        .w_full()
        .px(px(20.0))
        .py(px(4.0))
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .child(
            text(title)
                .flex_1()
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().muted_foreground),
        )
        .child(action)
}

pub(super) fn section_action_button(
    test_id: &'static str,
    label_en: &'static str,
    label_zh: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .test_id(test_id)
        .accessibility_label(move || Some(SharedString::from(tr(label_en, label_zh))))
        .w(px(24.0))
        .h(px(24.0))
        .rounded(px(7.0))
        .items_center()
        .justify_center()
        .hover(|s| s.bg(move || theme().sidebar_foreground.opacity(0.06)))
        .transition_colors()
        .active(|s| s.opacity(0.6))
        .cursor_pointer()
        .tooltip(tooltip().child(icon_tooltip(move || tr(label_en, label_zh).to_owned())))
        .on_press(on_press)
        .child(
            view()
                .text_color(move || theme().muted_foreground)
                .child(icon_sized(PLUS_ICON, 13.0)),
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
    workspace_display_name(workspace)
        .to_lowercase()
        .contains(query)
        || workspace
            .path
            .get()
            .to_string()
            .to_lowercase()
            .contains(query)
}
