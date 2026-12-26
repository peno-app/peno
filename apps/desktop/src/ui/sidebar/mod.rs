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
const CLOSE_SMALL_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>"#;
use workspace::workspace_block;

use nsh_base::theme;
use nsh_base::{HandleEdge, resize_handle, tooltip};
use nsh_core::element::desktop::title_bar;
use nsh_core::element::input;
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

use super::controls::{ControlSize, IconButton, IconButtonTone, RowButton, RowTone, USAGE_ICON};
use crate::i18n::tr;
use crate::state::workspace_drop::{
    FolderDropPreviewStyle, classify_folder_drop, folder_drop_preview_for, handle_folder_drop,
};
use crate::state::{SessionEntry, SessionModel, Store, WorkspaceModel, clamp_sidebar_width};
use crate::ui::theme::{rail_bg, rail_foreground, rail_muted, token_color};

/// Shared leading-icon column for sidebar item rows: Bot avatars, workspace
/// icons and session status dots all center in this column, and titles start
/// after [`ITEM_CONTENT_GAP`] so every list lines up on one vertical axis.
pub(super) const ITEM_LEAD_COLUMN_WIDTH: f32 = 18.0;
pub(super) const ITEM_CONTENT_GAP: f32 = 10.0;

/// Sessions shown in the sidebar: archived rows are hidden, and an empty
/// new-session draft stays out of the list until something is typed.
fn session_visible(model: SessionModel) -> bool {
    let (archived, draft, is_bot) = model
        .meta
        .with(|meta| (meta.archived, meta.draft, meta.bot_id.is_some()));
    !archived && !is_bot && (!draft || !model.draft.with(|draft| draft.is_empty()))
}

fn usage_entry(store: Store) -> impl IntoElement {
    let selected = move || store.usage_open_signal().get();
    view().w_full().child(
        RowButton::new(move || tr("Usage", "用量").to_owned())
            .tone(RowTone::Sidebar)
            .size(ControlSize::Lg)
            .test_id("usage-open")
            .selected(selected)
            .on_press(move || store.toggle_usage())
            .child(
                view()
                    .text_color(move || {
                        if selected() {
                            rail_foreground()
                        } else {
                            rail_muted()
                        }
                    })
                    .child(icon_sized(USAGE_ICON, 15.0)),
            )
            .child(
                text(move || tr("Usage", "用量"))
                    .flex_1()
                    .text_size(px(13.0))
                    .text_color(move || {
                        if selected() {
                            rail_foreground()
                        } else {
                            rail_foreground().opacity(0.94)
                        }
                    }),
            )
            .into_element(),
    )
}

fn brand_header() -> impl IntoElement {
    view()
        .flex_none()
        .w_full()
        .px(px(22.0))
        .pt(px(10.0))
        .pb(px(14.0))
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .child(
            image(asset!("logo.png"))
                .w(px(28.0))
                .h(px(28.0))
                .rounded(px(7.0))
                .flex_none(),
        )
        .child(
            text("Peno")
                .text_size(px(22.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(AdaptiveColor::rgb(0xFFF9EF, 0xFFF9EF)),
        )
}

fn sidebar_footer(store: Store) -> impl IntoElement {
    view()
        .flex_none()
        .w_full()
        .border_t_1()
        .border_t_color(move || token_color("rail-divider", rail_bg()))
        .px(px(16.0))
        .py(px(8.0))
        .child(
            view().w_full().child(
                RowButton::new(move || tr("Settings", "设置").to_owned())
                    .tone(RowTone::Sidebar)
                    .size(ControlSize::Lg)
                    .test_id("settings-open")
                    .selected(move || store.settings_open_signal().get())
                    .on_press(move || store.toggle_settings())
                    .child(
                        view()
                            .text_color(move || rail_muted())
                            .child(icon_sized(SETTINGS_ICON, 16.0)),
                    )
                    .child(
                        text(move || tr("Settings", "设置"))
                            .flex_1()
                            .text_size(px(14.0))
                            .text_color(move || rail_foreground()),
                    )
                    .child(
                        text("⌘ , ")
                            .text_size(px(13.0))
                            .text_color(move || rail_muted()),
                    )
                    .into_element(),
            ),
        )
}

fn sidebar_workspace_drop_preview_layer(store: Store) -> impl IntoElement {
    view()
        .test_id("sidebar-workspace-drop-preview")
        .absolute()
        .left(px(6.0))
        .right(px(6.0))
        .top(px(30.0))
        .bottom(px(6.0))
        .min_h(px(260.0))
        .pointer_events(PointerEvents::None)
        .accessible(false)
        .child(super::workspace_drop_overlay_card(
            store,
            FolderDropPreviewStyle::SidebarWorkspaces,
        ))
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
        .on_file_drag_enter(move |event: &FileDragEvent| {
            if store.folder_drop_blocked() {
                store.clear_folder_drop_preview();
                return;
            }
            store.set_folder_drop_preview(folder_drop_preview_for(
                classify_folder_drop(&event.uris, &event.links, false),
                FolderDropPreviewStyle::SidebarWorkspaces,
            ));
        })
        .on_file_drag_leave(move || store.schedule_folder_drop_leave())
        .on_file_drop(move |event: &FileDropEvent| {
            store.clear_folder_drop_preview();
            let kind = classify_folder_drop(&event.uris, &event.links, !event.files.is_empty());
            handle_folder_drop(store, kind);
        })
        .relative()
        .w(move || px(current_width()))
        .h_full()
        .flex_none()
        .flex_col()
        .bg(move || rail_bg())
        .border_r_1()
        .border_r_color(move || token_color("rail-divider", theme().border))
        .child(
            view()
                .flex_none()
                .h(px(44.0))
                .pl(move || title_bar().left + px(10.0))
                .pr(px(12.0))
                .flex_row()
                .items_center()
                .justify_end()
                .window_drag(true),
        )
        .child(brand_header())
        .child(
            view()
                .flex_none()
                .px(px(16.0))
                .pb(px(12.0))
                .pt(px(2.0))
                .child(
                    view()
                        .test_id("sidebar-search-card")
                        .w_full()
                        .h(px(36.0))
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .px(px(11.0))
                        .rounded(px(9.0))
                        .border_curve(BorderCurve::Continuous)
                        .border_1()
                        .border_color(move || token_color("rail-surface-border", rail_bg()))
                        .focus_within(|s| s.border_color(move || crate::ui::theme::accent_line()))
                        .bg(move || token_color("rail-surface", rail_bg()))
                        .cursor(Cursor::Text)
                        .on_press(move || search_ref.focus())
                        .child(
                            view()
                                .text_color(move || rail_muted())
                                .child(icon_sized(SEARCH_ICON, 15.0)),
                        )
                        .child(
                            input()
                                .test_id("sidebar-search")
                                .element_ref(&search_ref)
                                .accessible(true)
                                .role(AccessibilityRole::Search)
                                .label(move || {
                                    tr("Search bots, workspaces and sessions", "搜索工作区与会话")
                                })
                                .placeholder(move || {
                                    tr("Search workspaces and sessions", "搜索工作区与会话")
                                })
                                .placeholder_color(move || nsh_core::element::color(rail_muted()))
                                .value(move || query.get())
                                .auto_capitalize(AutoCapitalize::None)
                                .auto_correct(false)
                                .text_size(px(13.0))
                                .text_color(move || rail_foreground())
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
                                IconButton::new(
                                    "sidebar-search-clear",
                                    move || tr("Clear search", "清除搜索").to_owned(),
                                    icon_sized(CLOSE_SMALL_ICON, 12.0),
                                )
                                .size(ControlSize::Xs)
                                .tone(IconButtonTone::Sidebar)
                                .on_press(move || query.set(String::new()))
                                .into_element()
                            },
                        )),
                ),
        )
        .child(
            view()
                .flex_none()
                .px(px(16.0))
                .pb(px(8.0))
                .flex_col()
                .gap(px(2.0))
                .child(usage_entry(store))
                .child(
                    RowButton::new(move || tr("Automations", "定时任务").to_owned())
                        .tone(RowTone::Sidebar)
                        .size(ControlSize::Lg)
                        .test_id("automations-open")
                        .selected(move || store.automations_open_signal().get())
                        .on_press(move || store.open_automations())
                        .child(
                            view()
                                .text_color(move || {
                                    if store.automations_open_signal().get() {
                                        rail_foreground()
                                    } else {
                                        rail_muted()
                                    }
                                })
                                .child(icon_sized(CLOCK_ICON, 15.0)),
                        )
                        .child(
                            text(move || tr("Automations", "定时任务"))
                                .flex_1()
                                .text_size(px(14.0))
                                .text_color(move || {
                                    if store.automations_open_signal().get() {
                                        rail_foreground()
                                    } else {
                                        rail_foreground().opacity(0.94)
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
                            .text_size(px(12.0))
                            .text_color(move || rail_muted()),
                        )
                        .into_element(),
                )
                .child(
                    view()
                        .h(px(1.0))
                        .my(px(8.0))
                        .mx(px(4.0))
                        .bg(move || token_color("rail-divider", rail_bg())),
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
                        .relative()
                        .w_full()
                        .flex_col()
                        .pt(px(4.0))
                        .child(section_header(
                            move || tr("Workspaces", "工作区").to_owned(),
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(2.0))
                                .child(when(
                                    move || has_visible_workspaces.get(),
                                    move || {
                                        view()
                                            .tooltip(tooltip().child(icon_tooltip(move || {
                                                if any_expanded.get() {
                                                    tr("Collapse all workspaces", "折叠全部工作区")
                                                } else {
                                                    tr("Expand all workspaces", "展开全部工作区")
                                                }
                                            })))
                                            .child(
                                                IconButton::new(
                                                    "collapse-all-workspaces",
                                                    move || {
                                                        if any_expanded.get() {
                                                            tr("Collapse all", "折叠全部")
                                                                .to_owned()
                                                        } else {
                                                            tr("Expand all", "展开全部").to_owned()
                                                        }
                                                    },
                                                    collapse_all_icon(any_expanded),
                                                )
                                                .size(ControlSize::Sm)
                                                .tone(IconButtonTone::Sidebar)
                                                .on_press(move || {
                                                    store.set_all_workspaces_collapsed(
                                                        any_expanded.get_untracked(),
                                                    );
                                                })
                                                .into_element(),
                                            )
                                    },
                                ))
                                .child(section_action_button(
                                    "open-folder",
                                    "Open Folder",
                                    "打开文件夹",
                                    move || store.open_folder_dialog(),
                                ))
                                .into_element(),
                        ))
                        .child(when(move || !has_visible_workspaces.get(), sidebar_hint))
                        .child(each(
                            filtered,
                            |(workspace, _)| workspace.id,
                            move |item, _| {
                                let (workspace, index) = item.get();
                                workspace_block(store, workspace, index, query)
                            },
                        ))
                        .child(sidebar_workspace_drop_preview_layer(store)),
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
        .child(sidebar_footer(store))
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
                        .bg(move || crate::ui::theme::brand_accent().opacity(0.0))
                        .group_hover(|s| {
                            s.bg(move || crate::ui::theme::brand_accent().opacity(0.55))
                        })
                        .group_active(|s| {
                            s.bg(move || crate::ui::theme::brand_accent().opacity(0.9))
                        })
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
        .px(px(18.0))
        .pt(px(6.0))
        .pb(px(4.0))
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .child(
            text(title)
                .flex_1()
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || rail_muted()),
        )
        .child(action)
}

pub(super) fn section_action_button(
    test_id: &'static str,
    label_en: &'static str,
    label_zh: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    view()
        .flex_none()
        .tooltip(tooltip().child(icon_tooltip(move || tr(label_en, label_zh).to_owned())))
        .child(
            IconButton::new(
                test_id,
                move || tr(label_en, label_zh).to_owned(),
                icon_sized(PLUS_ICON, 13.0),
            )
            .size(ControlSize::Sm)
            .tone(IconButtonTone::Sidebar)
            .on_press(on_press)
            .into_element(),
        )
}

pub(crate) fn workspace_folder_name(workspace: &WorkspaceModel) -> String {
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
        || workspace_folder_name(workspace)
            .to_lowercase()
            .contains(query)
}
