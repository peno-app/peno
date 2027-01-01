//! Bridge for the Home sessions directory.
//!
//! Rust owns the workspace/session data, search filtering, age formatting,
//! action dispatch and navigation; TSX renders the toolbar, disclosure groups,
//! session rows and action sheets.

use super::super::*;
use super::chat;
use crate::i18n;
use std::collections::HashSet;
use std::time::Duration;

/// Home-only UI signals (relative-age clock and search-disclosure folds).
#[derive(Clone, Copy)]
struct HomeUi {
    clock: Signal<u64>,
    search_folds: Signal<HashSet<u64>>,
}

pub(super) fn init_home_ui() {
    let slot = global::<Option<HomeUi>>();
    if slot.get_untracked().is_some() {
        return;
    }
    let now = || chrono::Utc::now().timestamp_millis() as u64;
    let ui = HomeUi {
        clock: signal(now()),
        search_folds: signal(HashSet::new()),
    };
    set_interval(Duration::from_secs(60), {
        let clock = ui.clock;
        move || clock.set(now())
    });
    slot.set(Some(ui));
}

fn home_ui() -> HomeUi {
    let slot = global::<Option<HomeUi>>();
    slot.get_untracked()
        .expect("home UI initialized with the client")
}

/// A single session row's presentation, computed by Rust from the live `Session`.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SessionRowView {
    pub id: u64,
    pub title: String,
    pub agent: String,
    /// SVG markup of the provider icon, or empty for a monogram tile.
    pub agent_icon: String,
    pub monogram: String,
    pub age: String,
    pub age_spoken: String,
    pub status_icon: String,
    pub status_label: String,
    pub pinned: bool,
    pub pinned_label: String,
    pub preview: String,
    pub accessibility_label: String,
    pub long_press_hint: String,
    pub stacked: bool,
}

/// An empty-state card with an optional primary action.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct EmptyStateView {
    pub kind: String,
    pub title: String,
    pub hint: String,
    pub action_label: String,
    pub action_id: String,
    pub show_action: bool,
}

/// A workspace disclosure group and its matched session rows.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct WorkspaceGroupView {
    pub id: u64,
    pub name: String,
    pub detail: String,
    /// Built-in icon markup; empty when an uploaded image or default folder is used.
    pub icon_markup: String,
    /// Uploaded workspace icon as an image source, or empty.
    pub icon_image: String,
    pub expanded: bool,
    pub selected: bool,
    pub accessibility_label: String,
    pub accessibility_hint: String,
    pub disclosure_direction_rtl: bool,
    pub can_manage: bool,
    pub can_create: bool,
    pub pending: bool,
    pub no_agent_warning: String,
    pub search_group_id: String,
    pub sessions: Vec<SessionRowView>,
    pub empty: Option<EmptyStateView>,
}

/// Localized labels for the long-press action sheets.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ActionLabels {
    pub session_menu_title: String,
    pub session_rename: String,
    pub session_pin: String,
    pub session_unpin: String,
    pub session_archive: String,
    pub session_delete: String,
    pub workspace_menu_title: String,
    pub workspace_new_session: String,
    pub workspace_settings: String,
    pub workspace_remove: String,
    pub close: String,
    pub cancel: String,
    pub search: String,
    pub clear_search: String,
    pub new_session: String,
    pub recent_sessions_only: String,
    pub search_summary: String,
    pub offline_banner: String,
    pub status_title: String,
    pub status_connection: String,
    pub status_accessibility: String,
    pub toolbar_title: String,
    pub error: String,
    pub directory_kind: String,
    pub pending_actions: bool,
}

/// The complete state of the Home screen.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct HomeState {
    pub show_directory: bool,
    pub offline: bool,
    pub has_devices: bool,
    pub searching: bool,
    pub query: String,
    pub pending: bool,
    pub can_create: bool,
    pub show_usage_carousel: bool,
    pub show_usage_detail: bool,
    pub show_workspace_settings: bool,
    pub groups: Vec<WorkspaceGroupView>,
    pub empty_directory: Option<EmptyStateView>,
    pub labels: ActionLabels,
}

fn session_row_view(session: &Session, clock: u64) -> SessionRowView {
    let source = peno_provider_icons::for_agent(session.agent_id.as_deref(), &session.agent)
        .map(|s| s.to_owned())
        .unwrap_or_default();
    let age = i18n::session_age(session.updated_at_ms, clock);
    let status = i18n::session_badge_label(session.status, session.writable);
    let status_icon = match session.status {
        Status::Approval => ui::ICON_SHIELD_CHECK,
        Status::Running | Status::Loading => ui::sessions::ICON_SIGNAL,
        Status::Idle => ui::ICON_WARNING,
    };
    let preview = session
        .last_message
        .as_deref()
        .and_then(peno_chat_presentation::message_preview)
        .unwrap_or_else(|| i18n::preview_unavailable().to_owned());
    let mut parts = vec![session.title.clone(), session.agent.clone()];
    if let Some(last) = &session.last_message {
        parts.push(last.clone());
    }
    parts.push(i18n::session_access(session.status, session.writable).into());
    if session.pinned {
        parts.push(tr("Pinned", "已置顶").into());
    }
    if let Some(age) = &age {
        parts.push(age.spoken.clone());
    }
    SessionRowView {
        id: session.id,
        title: session.title.clone(),
        agent: session.agent.clone(),
        agent_icon: source,
        monogram: ui::sessions::monogram(&session.agent),
        age: age.as_ref().map(|a| a.compact.clone()).unwrap_or_default(),
        age_spoken: age.map(|a| a.spoken).unwrap_or_default(),
        status_icon: status_icon.to_owned(),
        status_label: status.unwrap_or_default().to_owned(),
        pinned: session.pinned,
        pinned_label: tr("Pinned", "已置顶").to_owned(),
        preview,
        accessibility_label: parts.join(", "),
        long_press_hint: tr("Long press for actions", "长按管理会话").to_owned(),
        stacked: status.is_some() && session.pinned,
    }
}

fn empty_state(
    kind: &str,
    title: String,
    hint: String,
    action_id: &str,
    show_action: bool,
) -> EmptyStateView {
    EmptyStateView {
        kind: kind.to_owned(),
        title,
        hint,
        action_label: match action_id {
            "new-empty" => i18n::new_session().to_owned(),
            "clear-search" => i18n::clear_search().to_owned(),
            "empty-desktops" => i18n::my_desktops().to_owned(),
            _ => String::new(),
        },
        action_id: action_id.to_owned(),
        show_action,
    }
}

fn status_connection(chat: Chat) -> String {
    if chat.phase.get() != Phase::Online {
        return tr("Offline", "离线").to_owned();
    }
    let route = match chat.transport.get() {
        Some(probe::link::Transport::Direct) => {
            Some(tr("Connected  ·  Local network", "已连接  ·  局域网直连").to_owned())
        }
        _ => chat.devices.with(|devices| {
            devices.current().map(|c| {
                format!(
                    "{}  ·  {}",
                    tr("Connected", "已连接"),
                    i18n::connection_route_label(&c.url)
                )
            })
        }),
    };
    route.unwrap_or_else(|| tr("Connected", "已连接").to_owned())
}

/// The Home screen's live state.
#[module]
pub struct Home;

#[module]
impl Home {
    /// The live Home directory state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<HomeState> {
        let chat = chat();
        computed(move || {
            let online = chat.phase.get() == Phase::Online;
            let show_directory = online || !chat.workspaces.with(|w| w.is_empty());
            let searching = chat.query.with(Option::is_some);
            let query = chat
                .query
                .with(|q| q.as_deref().unwrap_or_default().trim().to_lowercase());
            let ui_state = home_ui();
            let clock = ui_state.clock.get();
            let pending = chat.pending.get();
            let can_create = !pending && online && !chat.agents.with(Vec::is_empty);
            let can_manage = chat.capabilities.with(|c| c.manage);
            let search_folds = ui_state.search_folds.with(|f| f.clone());
            let groups: Vec<WorkspaceGroupView> = chat.workspaces.with(|pages| {
                pages
                    .iter()
                    .filter_map(|page| {
                        let all = query.is_empty() || page.name.to_lowercase().contains(&query);
                        let rows: Vec<_> = page
                            .sessions
                            .iter()
                            .enumerate()
                            .filter(|(_, s)| {
                                all || s.title.to_lowercase().contains(&query)
                                    || s.agent.to_lowercase().contains(&query)
                            })
                            .collect();
                        let count = if searching {
                            rows.len()
                        } else {
                            page.sessions.len()
                        };
                        if searching && rows.is_empty() {
                            return None;
                        }
                        let (icon_markup, icon_image) = match &page.icon {
                            Some(probe::app::WorkspaceIcon::Builtin { id }) => (
                                ui::folders::workspace_icon_markup(id)
                                    .unwrap_or_default()
                                    .to_owned(),
                                String::new(),
                            ),
                            Some(probe::app::WorkspaceIcon::Image { hash }) => chat
                                .workspace_icon_cache
                                .with(|cache| cache.get(hash).cloned())
                                .map(|src| (String::new(), src.to_string()))
                                .unwrap_or_default(),
                            None => (String::new(), String::new()),
                        };
                        let id = page.id;
                        let expanded = if searching {
                            !search_folds.contains(&id)
                        } else {
                            chat.workspace_expanded.with(|ids| ids.contains(&id))
                        };
                        let selected = chat.active_workspace.get() == id;
                        let empty = if !searching && rows.is_empty() {
                            Some(if selected {
                                let (title, _) = i18n::empty_session_list(false, true);
                                empty_state(
                                    "sessions",
                                    title.to_owned(),
                                    if can_create {
                                        i18n::new_session_empty_hint().to_owned()
                                    } else {
                                        i18n::request_error(Problem::NoAgent).to_owned()
                                    },
                                    "new-empty",
                                    can_create,
                                )
                            } else {
                                empty_state(
                                    "compact-sessions",
                                    i18n::empty_session_list(false, true).0.to_owned(),
                                    String::new(),
                                    "",
                                    false,
                                )
                            })
                        } else {
                            None
                        };
                        let detail = i18n::session_count(count, page.truncated);
                        Some(WorkspaceGroupView {
                            id,
                            name: page.name.clone(),
                            detail: detail.clone(),
                            icon_markup,
                            icon_image,
                            expanded,
                            selected,
                            accessibility_label: i18n::workspace_label(&page.name, Some(&detail)),
                            accessibility_hint: i18n::workspace_disclosure(expanded).to_owned(),
                            disclosure_direction_rtl: false,
                            can_manage: !searching && can_manage,
                            can_create: !searching && can_create,
                            pending,
                            no_agent_warning: if !searching
                                && selected
                                && chat.agents.with(Vec::is_empty)
                                && !rows.is_empty()
                            {
                                i18n::request_error(Problem::NoAgent).to_owned()
                            } else {
                                String::new()
                            },
                            search_group_id: if searching {
                                format!("search-group-{id}")
                            } else {
                                String::new()
                            },
                            sessions: rows
                                .into_iter()
                                .map(|(_, s)| session_row_view(s, clock))
                                .collect(),
                            empty,
                        })
                    })
                    .collect()
            });
            let empty_directory = if pending && chat.workspaces.with(Vec::is_empty) {
                Some(empty_state(
                    "loading",
                    i18n::loading_workspaces().to_owned(),
                    String::new(),
                    "",
                    false,
                ))
            } else if searching {
                let (title, hint) = i18n::empty_session_list(true, false);
                Some(empty_state(
                    "search",
                    title.to_owned(),
                    hint.to_owned(),
                    "clear-search",
                    true,
                ))
            } else if chat.error.with(String::is_empty) {
                Some(empty_state(
                    "workspaces",
                    i18n::empty_folders_title().to_owned(),
                    i18n::empty_folders().to_owned(),
                    "empty-desktops",
                    true,
                ))
            } else {
                None
            };
            let matched = groups.iter().map(|g| g.sessions.len()).sum::<usize>();
            let group_count = groups.len();
            let search_summary = if searching {
                format!(
                    "{} · {}",
                    i18n::search_result_count(matched),
                    i18n::search_group_count(group_count)
                )
            } else {
                String::new()
            };
            let connection = status_connection(chat);
            let status_title = chat.active_desktop_label();
            let labels = ActionLabels {
                session_menu_title: tr("Session actions", "会话操作").to_owned(),
                session_rename: i18n::rename().to_owned(),
                session_pin: tr("Pin session", "置顶会话").to_owned(),
                session_unpin: tr("Unpin session", "取消置顶").to_owned(),
                session_archive: i18n::archive().to_owned(),
                session_delete: i18n::delete().to_owned(),
                workspace_menu_title: tr("Workspace actions", "工作区操作").to_owned(),
                workspace_new_session: tr("New session here", "在此工作区新建会话").to_owned(),
                workspace_settings: tr("Workspace settings", "工作区设置").to_owned(),
                workspace_remove: tr("Remove workspace", "移除工作区").to_owned(),
                close: tr("Close", "关闭").to_owned(),
                cancel: i18n::cancel().to_owned(),
                search: i18n::search_sessions().to_owned(),
                clear_search: i18n::clear_search().to_owned(),
                new_session: i18n::new_session().to_owned(),
                recent_sessions_only: tr("Recent sessions only", "仅显示最近会话").to_owned(),
                search_summary,
                offline_banner: tr(
                    "Showing saved sessions · Reconnecting…",
                    "正在显示已保存的会话 · 正在重连…",
                )
                .to_owned(),
                status_title: status_title.clone(),
                status_connection: connection.clone(),
                status_accessibility: format!("{status_title} · {connection}"),
                toolbar_title: tr("Sessions", "会话").to_owned(),
                error: chat.error.get(),
                directory_kind: if searching {
                    "chat-search-groups".to_owned()
                } else {
                    "chat-folders".to_owned()
                },
                pending_actions: pending,
            };
            HomeState {
                show_directory,
                offline: !online,
                has_devices: chat.has_devices(),
                searching,
                query: chat.query.with(|q| q.clone().unwrap_or_default()),
                pending,
                can_create,
                show_usage_carousel: chat.capabilities.with(|c| c.quotas)
                    && !chat.visible_quotas.with(Vec::is_empty),
                show_usage_detail: chat.capabilities.with(|c| c.quotas)
                    && chat.usage_sheet.with(Option::is_some),
                show_workspace_settings: chat.workspace_settings.with(Option::is_some),
                groups,
                empty_directory,
                labels,
            }
        })
    }

    /// Updates the search query.
    pub fn set_query(query: String, _cx: &mut ModuleCx) {
        chat().query.set(Some(query));
    }

    /// Opens search with an empty query.
    pub fn begin_search(_cx: &mut ModuleCx) {
        chat().query.set(Some(String::new()));
    }

    /// Closes search and dismisses the keyboard.
    pub fn cancel_search(_cx: &mut ModuleCx) {
        dismiss_keyboard();
        chat().query.set(None);
    }

    /// Opens the My desktops route.
    pub fn open_devices(_cx: &mut ModuleCx) {
        chat().open_devices();
    }

    /// Creates a new session in the active workspace.
    pub fn create_default_session(_cx: &mut ModuleCx) {
        chat().create_default_session();
    }

    /// Creates a new session in the given workspace.
    pub fn new_session_in_workspace(workspace: u64, _cx: &mut ModuleCx) {
        chat().new_session_in_workspace(workspace);
    }

    /// Opens a session's conversation route.
    pub fn open_conversation(workspace: u64, session: u64, _cx: &mut ModuleCx) {
        dismiss_keyboard();
        let chat = chat();
        if let Some((_, row)) = find_session(chat, session) {
            chat.open_conversation(workspace, row);
        }
    }

    /// Expands or folds a workspace disclosure.
    pub fn toggle_workspace(workspace: u64, _cx: &mut ModuleCx) {
        chat().toggle_workspace(workspace);
    }

    /// Folds or unfolds a workspace while searching.
    pub fn toggle_search_fold(workspace: u64, _cx: &mut ModuleCx) {
        home_ui().search_folds.update(|folds| {
            if !folds.remove(&workspace) {
                folds.insert(workspace);
            }
        });
    }

    /// Opens the workspace settings sheet.
    pub fn open_workspace_settings(workspace: u64, _cx: &mut ModuleCx) {
        chat().open_workspace_settings(workspace);
    }

    /// Confirms removing a workspace.
    pub fn confirm_remove_workspace(workspace: u64, _cx: &mut ModuleCx) {
        chat().confirm_remove_workspace(workspace);
    }

    /// Runs a rename, pin, archive or delete session action.
    pub fn session_action(session: u64, action: String, _cx: &mut ModuleCx) {
        let chat = chat();
        let Some((_, row)) = find_session(chat, session) else {
            return;
        };
        match action.as_str() {
            "rename" => chat.rename_listed_session(row),
            "pin" => chat.pin_listed_session(session, !row.pinned),
            "archive" => chat.archive_listed_session(row),
            "delete" => chat.delete_listed_session(row),
            _ => {}
        }
    }
}

fn find_session(chat: Chat, id: u64) -> Option<(u64, Session)> {
    chat.workspaces.with(|pages| {
        pages.iter().find_map(|page| {
            page.sessions
                .iter()
                .find(|s| s.id == id)
                .map(|s| (page.id, s.clone()))
        })
    })
}

/// The native usage carousel, mounted above the TSX Home screen.
#[component]
pub fn HomeUsageCarousel() -> impl IntoElement {
    chat().usage_carousel()
}

/// The native usage-detail sheet, mounted above the TSX Home screen.
#[component]
pub fn HomeUsageDetailSheet() -> impl IntoElement {
    chat().usage_detail_sheet()
}

/// The native workspace settings sheet, mounted above the TSX Home screen.
#[component]
pub fn HomeWorkspaceSettingsSheet() -> impl IntoElement {
    chat().workspace_settings_sheet()
}

/// The props of [`HomeEmptyIllustration`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct HomeEmptyIllustrationProps {
    /// The empty-state kind (`search`, `workspaces`, `sessions` or `loading`).
    pub kind: Prop<String>,
}

/// The native empty-state illustration.
#[component]
pub fn HomeEmptyIllustration(props: HomeEmptyIllustrationProps) -> impl IntoElement {
    ui::sessions::empty_illustration(match props.kind.get().as_str() {
        "search" => "search",
        "workspaces" => "workspaces",
        _ => "sessions",
    })
}
