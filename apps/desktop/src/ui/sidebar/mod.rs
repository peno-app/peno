//! Navigation rail and resizable, searchable directory for the current pane.

mod bots;
mod empty;
mod icons;
mod management;
mod menus;
mod rail;
mod rename;
pub(super) use rename::rename_dialog;
mod session;
mod workspace;

use crate::agent::provider::ProviderKind;
use crate::state::{AutomationId, MainPane};
use empty::{collapse_all_icon, sidebar_hint, sidebar_search_empty};
use icons::{SEARCH_ICON, icon_tooltip};
pub(crate) use icons::{builtin_icon_info, icon_sized};
use nsh_core::element::{LinkedSignal, linked_signal};
use workspace::workspace_block;

use nsh_base::{HandleEdge, resize_handle, theme, tooltip};
use nsh_core::element::desktop::title_bar;
use nsh_core::element::input;
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

use super::controls::{
    CLOSE_ICON, ControlSize, IconButton, IconButtonTone, RowButton, RowTone, USAGE_ICON,
};
use crate::i18n::tr;
use crate::state::workspace_drop::{
    FolderDropPreviewStyle, classify_folder_drop, folder_drop_preview_for, handle_folder_drop,
};
use crate::state::{
    MIN_SIDEBAR_WIDTH, RenameTarget, SessionEntry, SessionModel, Store, WorkspaceModel,
    clamp_sidebar_width,
};

pub(super) const ITEM_LEAD_COLUMN_WIDTH: f32 = 18.0;
pub(super) const ITEM_CONTENT_GAP: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Directory {
    Sessions,
    Schedule,
    Bots,
    Usage,
}

impl Directory {
    fn title(self) -> String {
        match self {
            Self::Sessions => tr("Sessions", "会话"),
            Self::Schedule => tr("Automations", "定时任务"),
            Self::Bots => tr("Bots", "Bot"),
            Self::Usage => tr("Usage", "用量"),
        }
    }

    fn search_label(self) -> String {
        match self {
            Self::Sessions => tr("Search sessions", "搜索会话"),
            Self::Schedule => tr("Search automations", "搜索定时任务"),
            Self::Bots => tr("Search bots", "搜索 Bot"),
            Self::Usage => tr("Search providers", "搜索智能体"),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Navigation {
    pub directory: Memo<Option<Directory>>,
    pub automation: LinkedSignal<Option<AutomationId>>,
    pub provider: LinkedSignal<Option<ProviderKind>>,
}

impl Navigation {
    pub fn new(store: Store) -> Self {
        let directory = computed(move || match store.main_pane_signal().get() {
            MainPane::Remote => None,
            MainPane::Usage => Some(Directory::Usage),
            MainPane::Schedule => Some(Directory::Schedule),
            MainPane::Chat if store.bots_open() => Some(Directory::Bots),
            MainPane::Chat => Some(Directory::Sessions),
        });
        // Reset filters on navigation or membership changes, never on a run or quota refresh.
        let tasks = computed(move || {
            store
                .automations_signal()
                .with(|rows| rows.iter().map(|a| a.id).collect::<Vec<_>>())
        });
        let providers = computed(move || {
            store
                .quotas_signal()
                .with(|rows| rows.iter().map(|q| q.provider).collect::<Vec<_>>())
        });
        Self {
            directory,
            automation: linked_signal(move || directory.with(|_| tasks.with(|_| None))),
            provider: linked_signal(move || directory.with(|_| providers.with(|_| None))),
        }
    }
}

// Do not shrink the reading pane to make room for a previously saved wide sidebar.
// This constraint is local: resizing the window should never rewrite the user's preference.
fn directory_width(requested: f32, window_width: f32) -> f32 {
    let available = (window_width - rail::WIDTH - 580.0).max(MIN_SIDEBAR_WIDTH);
    clamp_sidebar_width(requested).min(available)
}

fn session_matches(model: SessionModel, query: &str, folder_matches: bool) -> bool {
    model.meta.with(|meta| {
        !meta.archived
            && meta.bot_id.is_none()
            && (!meta.draft || !model.draft.with(|draft| draft.is_empty()))
            && (folder_matches || meta.title.to_lowercase().contains(query))
    })
}

fn directory_header(store: Store, folded: Signal<bool>, directory: Directory) -> impl IntoElement {
    const SPLIT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><rect x="3" y="4" width="18" height="16" rx="2"/><path d="M9 4v16"/></svg>"#;
    const COMPOSE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.8"><path d="M13 5H6q-3 0-3 3v10q0 3 3 3h10q3 0 3-3v-6M9 15l1-4 9-9 3 3-9 9z"/></svg>"#;
    let bots = directory == Directory::Bots;
    let has_project = computed(move || {
        store
            .active_workspace()
            .is_some_and(|ws| ws.bot_owner.is_none())
    });
    let hide_label = move || match directory {
        Directory::Sessions => tr("Hide sessions", "隐藏会话列表"),
        Directory::Schedule => tr("Hide automations", "隐藏定时任务列表"),
        Directory::Bots => tr("Hide bots", "隐藏 Bot 列表"),
        Directory::Usage => tr("Hide usage", "隐藏用量列表"),
    };
    let action_label = move || {
        if bots {
            tr("New Bot", "新建 Bot")
        } else if has_project.get() {
            tr("Start a new session", "开始新会话")
        } else {
            tr("Open folder…", "打开文件夹…")
        }
    };
    view()
        .flex_none()
        .w_full()
        .h(px(66.0))
        .pl(move || px(20.0_f32.max(title_bar().left.0 - rail::WIDTH + 8.0)))
        .pr_4()
        .flex_row()
        .items_center()
        .gap_1()
        .window_drag(true)
        .child(
            text(move || directory.title())
                .test_id("sidebar-title")
                .role(AccessibilityRole::Header)
                .accessibility_level(2)
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .text_size(px(19.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().sidebar_foreground),
        )
        .child(
            view()
                .window_drag(false)
                .tooltip(tooltip().child(icon_tooltip(hide_label)))
                .child(
                    IconButton::new("sidebar-hide", hide_label, icon_sized(SPLIT, 17.0))
                        .tone(IconButtonTone::Sidebar)
                        .on_press(move || folded.set(true))
                        .into_element(),
                ),
        )
        .when(
            matches!(directory, Directory::Sessions | Directory::Bots),
            |header| {
                header.child(
                    view()
                        .window_drag(false)
                        .tooltip(tooltip().child(icon_tooltip(action_label)))
                        .child(
                            IconButton::new(
                                if bots {
                                    "bot-new"
                                } else {
                                    "sidebar-new-session"
                                },
                                action_label,
                                dynamic(move || {
                                    icon_sized(
                                        if bots {
                                            icons::PLUS_ICON
                                        } else if has_project.get() {
                                            COMPOSE
                                        } else {
                                            icons::FOLDER_OPEN_ICON
                                        },
                                        17.0,
                                    )
                                }),
                            )
                            .tone(IconButtonTone::Primary)
                            .size(ControlSize::Lg)
                            .on_press(move || {
                                if bots {
                                    store.open_new_bot()
                                } else if has_project.get_untracked() {
                                    store.new_session()
                                } else {
                                    store.open_folder_dialog()
                                }
                            })
                            .into_element(),
                        ),
                )
            },
        )
}

fn sidebar_footer(store: Store) -> impl IntoElement {
    view()
        .flex_none()
        .w_full()
        .border_t_1()
        .border_t_color(move || theme().sidebar_border)
        .px_3()
        .py_2()
        .child(
            RowButton::new(|| tr("Open folder…", "打开文件夹…"))
                .test_id("sidebar-open-folder")
                .tone(RowTone::Sidebar)
                .size(ControlSize::Lg)
                .on_press(move || store.open_folder_dialog())
                .child(
                    view()
                        .text_color(move || theme().muted_foreground)
                        .child(icon_sized(icons::FOLDER_OPEN_ICON, 17.0)),
                )
                .child(
                    text(|| tr("Open folder…", "打开文件夹…"))
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || theme().muted_foreground),
                )
                .into_element(),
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

fn search_field(
    store: Store,
    query: Signal<String>,
    folded: Signal<bool>,
    directory: Directory,
) -> impl IntoElement {
    let search_ref = element_ref();
    effect(move || {
        if store.sidebar_search_focus_request_signal().get() {
            store.clear_sidebar_search_focus_request();
            folded.set(false);
            search_ref.focus();
        }
    });
    view().flex_none().px_4().pt_1().pb_3().child(
        view()
            .test_id("sidebar-search-card")
            .w_full()
            .h(px(34.0))
            .flex_row()
            .items_center()
            .gap_2()
            .px_3()
            .rounded(px(9.0))
            .border_curve(BorderCurve::Continuous)
            .border_1()
            .border_color(move || theme().input)
            .focus_within(|s| s.border_color(crate::ui::theme::accent_line))
            .bg(move || theme().card)
            .cursor(Cursor::Text)
            .on_press(move || search_ref.focus())
            .child(
                view()
                    .text_color(move || theme().muted_foreground)
                    .child(icon_sized(SEARCH_ICON, 16.0)),
            )
            .child(
                input()
                    .test_id("sidebar-search")
                    .element_ref(&search_ref)
                    .accessible(true)
                    .role(AccessibilityRole::Search)
                    .label(move || match directory {
                        Directory::Sessions => {
                            tr("Search workspaces and sessions", "搜索工作区与会话")
                        }
                        _ => directory.search_label(),
                    })
                    .placeholder(move || directory.search_label())
                    .placeholder_color(move || nsh_core::element::color(theme().muted_foreground))
                    .value(move || query.get())
                    .auto_capitalize(AutoCapitalize::None)
                    .auto_correct(false)
                    .text_size(px(13.0))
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
                    IconButton::new(
                        "sidebar-search-clear",
                        || tr("Clear search", "清除搜索"),
                        icon_sized(CLOSE_ICON, 14.0),
                    )
                    .size(ControlSize::Xs)
                    .tone(IconButtonTone::Sidebar)
                    .on_press(move || query.set(String::new()))
                    .into_element()
                },
            )),
    )
}

fn directory_list(store: Store, query: Signal<String>) -> impl IntoElement {
    let workspaces = store.workspaces_signal();
    let has_visible_workspaces = computed(move || {
        workspaces
            .get()
            .iter()
            .any(|workspace| workspace.bot_owner.is_none())
    });
    let search = computed(move || query.with(|q| q.trim().to_lowercase()));
    let searching = move || search.with(|q| !q.is_empty());
    let filtered = computed(move || {
        let q = search.get();
        workspaces.with(|all| {
            all.iter()
                .copied()
                .enumerate()
                .filter_map(|(index, workspace)| {
                    if workspace.bot_owner.is_some() {
                        return None;
                    }
                    if q.is_empty() {
                        return Some((workspace, index, 0));
                    }
                    let folder = workspace_matches_query(&workspace, &q);
                    let count = workspace.sessions.with(|rows| {
                        rows.iter()
                            .filter(|entry| session_matches(entry.model, &q, folder))
                            .count()
                    });
                    (folder || count > 0).then_some((workspace, index, count.max(1)))
                })
                .collect::<Vec<_>>()
        })
    });
    let result_count =
        computed(move || filtered.with(|rows| rows.iter().map(|(_, _, n)| n).sum::<usize>()));
    let any_expanded = computed(move || {
        workspaces
            .get()
            .iter()
            .filter(|workspace| workspace.bot_owner.is_none())
            .any(|workspace| !workspace.collapsed.get())
    });
    let fold_label = move || {
        if any_expanded.get() {
            tr("Collapse all", "折叠全部")
        } else {
            tr("Expand all", "展开全部")
        }
    };
    let actions = view()
        .flex_row()
        .items_center()
        .gap_1()
        .child(when(has_visible_workspaces, move || {
            view()
                .tooltip(tooltip().child(icon_tooltip(fold_label)))
                .child(
                    IconButton::new(
                        "collapse-all-workspaces",
                        fold_label,
                        collapse_all_icon(any_expanded),
                    )
                    .size(ControlSize::Sm)
                    .tone(IconButtonTone::Sidebar)
                    .on_press(move || {
                        store.set_all_workspaces_collapsed(any_expanded.get_untracked())
                    })
                    .into_element(),
                )
        }))
        .child(section_action_button(
            "open-folder",
            super::FOLDER_PLUS_ICON,
            "Open Folder",
            "打开文件夹",
            move || store.open_folder_dialog(),
        ));
    scroll()
        .flex_1()
        .w_full()
        .child(
            view()
                .test_id("workspaces-section")
                .relative()
                .w_full()
                .flex_col()
                .pt_1()
                .child(
                    view()
                        .style_when(
                            move || searching() && result_count.get() == 0,
                            |s| s.hidden(),
                        )
                        .child(section_header(
                            move || {
                                if searching() {
                                    crate::i18n::search_result_count(result_count.get())
                                } else {
                                    tr("Workspaces", "工作区")
                                }
                            },
                            actions.style_when(searching, |s| s.hidden()),
                        )),
                )
                .child(when(
                    move || !searching() && !has_visible_workspaces.get(),
                    move || sidebar_hint(store),
                ))
                .child(each(
                    filtered,
                    |(workspace, index, _)| (workspace.id, *index),
                    move |item, _| {
                        let (workspace, index, _) = item.get_untracked();
                        workspace_block(store, workspace, index, query)
                    },
                ))
                .child(sidebar_workspace_drop_preview_layer(store)),
        )
        .child(when(
            move || searching() && result_count.get() == 0,
            move || sidebar_search_empty(query, Directory::Sessions),
        ))
}

pub(super) fn sidebar(store: Store, navigation: Navigation) -> impl IntoElement {
    let width = store.sidebar_width_signal();
    let drag_start = signal(width.get_untracked());
    let drag_width = signal(None::<f32>);
    let current_width = move || {
        directory_width(
            drag_width.get().unwrap_or_else(|| width.get()),
            window().width.0,
        )
    };
    let folded = signal(false);
    let sessions_query = signal(String::new());
    let schedule_query = signal(String::new());
    let bots_query = signal(String::new());
    let usage_query = signal(String::new());
    // Each directory keeps its query across switches. Folding keeps the current list mounted.
    let directory = view()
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
        .style_when(
            move || folded.get() || navigation.directory.get().is_none(),
            |s| s.hidden(),
        )
        .bg(move || theme().sidebar)
        .border_r_1()
        .border_r_color(move || theme().sidebar_border)
        .child(dynamic(move || {
            let Some(page) = navigation.directory.get() else {
                return view();
            };
            untracked(|| {
                let query = match page {
                    Directory::Sessions => sessions_query,
                    Directory::Schedule => schedule_query,
                    Directory::Bots => bots_query,
                    Directory::Usage => usage_query,
                };
                let body = view()
                    .flex_1()
                    .w_full()
                    .child(directory_header(store, folded, page))
                    .child(search_field(store, query, folded, page));
                match page {
                    Directory::Sessions => body
                        .child(directory_list(store, query))
                        .child(sidebar_footer(store)),
                    Directory::Bots => body.child(bots::directory_list(store, query)),
                    Directory::Schedule => {
                        body.child(management::automations(store, query, navigation.automation))
                    }
                    Directory::Usage => {
                        body.child(management::usage(store, query, navigation.provider))
                    }
                }
            })
        }))
        .child(
            resize_handle()
                .axis(Axis::Horizontal)
                .edge(HandleEdge::Trailing)
                .accessibility_label(move || {
                    Some(SharedString::from(tr("Resize sidebar", "调整侧边栏宽度")))
                })
                .on_drag_start(move || drag_start.set(current_width()))
                .on_drag_move(move |offset: &Points| {
                    drag_width.set(Some(drag_start.get_untracked() + offset.0))
                })
                .on_drag_end(move |offset: &Points| {
                    let next =
                        directory_width(drag_start.get_untracked() + offset.0, window().width.0);
                    drag_width.set(None);
                    store.set_sidebar_width(next);
                })
                .child(
                    view()
                        .test_id("sidebar-resize-handle")
                        .w(px(3.0))
                        .h_full()
                        .bg(AdaptiveColor::TRANSPARENT)
                        .group_hover(|s| {
                            s.bg(move || crate::ui::theme::brand_accent().opacity(0.55))
                        })
                        .group_active(|s| s.bg(crate::ui::theme::brand_accent))
                        .transition_colors()
                        .duration(super::controls::feedback_ms),
                ),
        );
    view()
        .flex_none()
        .flex_row()
        .h_full()
        .child(rail::navigation(store, folded, navigation.directory))
        .child(directory)
}

pub(super) fn section_header(
    title: impl Fn() -> String + 'static,
    action: impl IntoElement,
) -> impl IntoElement {
    view()
        .w_full()
        .px_4()
        .pt_2()
        .pb_2()
        .flex_row()
        .items_center()
        .gap_1()
        .child(
            text(title)
                .flex_1()
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().muted_foreground),
        )
        .child(action)
}

pub(super) fn section_action_button(
    test_id: &'static str,
    icon: &'static str,
    label_en: &'static str,
    label_zh: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    view()
        .flex_none()
        .tooltip(tooltip().child(icon_tooltip(move || tr(label_en, label_zh))))
        .child(
            IconButton::new(
                test_id,
                move || tr(label_en, label_zh),
                icon_sized(icon, 17.0),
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
