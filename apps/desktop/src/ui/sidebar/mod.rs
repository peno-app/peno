//! Navigation rail and resizable, searchable directory for the current pane.

mod empty;
mod icons;
mod menus;
mod session;
pub(crate) use session::format_relative_time;
mod workspace;

use crate::agent::provider::ProviderKind;
use crate::state::{AutomationId, MainPane};
use empty::{collapse_all_icon, sidebar_hint, sidebar_search_empty};
use icons::icon_tooltip;
pub(crate) use icons::{builtin_icon_info, icon_sized};
use nsh_core::element::{LinkedSignal, linked_signal};
use workspace::workspace_block;

use nsh_base::{theme, tooltip};
use nsh_core::prelude::*;

use super::controls::{ControlSize, IconButton, IconButtonTone, RowButton, RowTone};
use crate::i18n::tr;
use crate::state::workspace_drop::FolderDropPreviewStyle;
use crate::state::{RenameTarget, SessionEntry, SessionModel, Store, WorkspaceModel};

pub(super) const ITEM_LEAD_COLUMN_WIDTH: f32 = 18.0;
pub(super) const ITEM_CONTENT_GAP: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Directory {
    Sessions,
    Schedule,
    Bots,
    Usage,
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

fn session_matches(model: SessionModel, query: &str, folder_matches: bool) -> bool {
    model.meta.with(|meta| {
        !meta.archived
            && meta.bot_id.is_none()
            && (!meta.draft || !model.draft.with(|draft| draft.is_empty()))
            && (folder_matches || meta.title.to_lowercase().contains(query))
    })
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

/// The workspaces and sessions of the directory pane (not yet ported to TSX).
pub(super) fn session_tree(store: Store, query: Signal<String>) -> impl IntoElement {
    view()
        .flex_1()
        .w_full()
        .child(directory_list(store, query))
        .child(sidebar_footer(store))
}
