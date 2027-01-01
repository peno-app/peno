//! Directory pane state and commands.

use nsh_core::element::computed;
use nsh_core::prelude::*;

use super::store;
use crate::agent::provider::ProviderKind;
use crate::state::workspace_drop::{
    FolderDropPreviewStyle, classify_folder_drop, folder_drop_preview_for, handle_folder_drop,
};
use crate::state::{
    Bot, RenameTarget, SessionEntry, SessionStatus, Store, WorkspaceIcon, WorkspaceModel,
};
use crate::ui::{
    Directory, avatar_markup, builtin_icon_info, format_relative_time, workspace_display_name,
    workspace_folder_name,
};
use crate::{i18n::reveal_label_en_zh, i18n::tr};

const FOLDER: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>"#;

/// One bot's row.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BotEntry {
    /// Bot id.
    pub id: u32,
    /// Name.
    pub name: String,
    /// Avatar as SVG.
    pub avatar: String,
    /// The bot takes messages.
    pub enabled: bool,
    /// Its home chat is open.
    pub selected: bool,
    /// `attention`, `running` or `idle`.
    pub activity: String,
    /// Time since the last activity.
    pub updated: String,
    /// Lowercase name, summary and chat titles, for search.
    pub search: String,
}

/// A row that filters the page beside the pane.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct FilterEntry {
    /// Filter id.
    pub id: String,
    /// Label.
    pub name: String,
    /// SVG mark.
    pub icon: String,
}

/// What the directory pane shows.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct DirectoryState {
    /// `sessions`, `schedule`, `bots`, `usage`, or empty on the Remote page.
    pub page: String,
    /// The pane is hidden.
    pub folded: bool,
    /// Saved width.
    pub width: f64,
    /// A folder workspace is active.
    pub has_project: bool,
    /// The search field should take the focus.
    pub focus_search: bool,
    /// Bots.
    pub bots: Vec<BotEntry>,
    /// Automations.
    pub automations: Vec<FilterEntry>,
    /// Picked automation id; empty for all.
    pub automation: String,
    /// Providers with usage.
    pub providers: Vec<FilterEntry>,
    /// Picked provider id; empty for all.
    pub provider: String,
    /// Usage is being fetched.
    pub loading_usage: bool,
}

fn bot_entry(store: Store, bot: &Bot) -> BotEntry {
    let mut attention = false;
    let mut running = false;
    let mut updated_at = 0_u64;
    for workspace in store.workspaces_signal().get() {
        for entry in workspace.sessions.get() {
            let meta = entry.model.meta.get();
            if meta.bot_id != Some(bot.id) || !meta.bot_home || meta.archived {
                continue;
            }
            updated_at = updated_at.max(meta.updated_at);
            if entry.model.attention.get()
                || matches!(meta.status, SessionStatus::WaitingPermission)
            {
                attention = true;
            } else if matches!(meta.status, SessionStatus::Running) {
                running = true;
            }
        }
    }
    let mut search = vec![bot.name.to_lowercase(), bot.summary.to_lowercase()];
    search.extend(
        store
            .bot_sessions(bot.id)
            .iter()
            .map(|chat| chat.entry.model.meta.with(|meta| meta.title.to_lowercase())),
    );
    BotEntry {
        id: u32::try_from(bot.id).unwrap_or(u32::MAX),
        name: bot.name.clone(),
        avatar: avatar_markup(bot.avatar_id()).to_owned(),
        enabled: bot.enabled,
        selected: store.active_session().is_some_and(|session| {
            session
                .meta
                .with(|meta| meta.bot_id == Some(bot.id) && meta.bot_home)
        }),
        activity: if attention {
            "attention"
        } else if running {
            "running"
        } else {
            "idle"
        }
        .to_owned(),
        updated: format_relative_time(updated_at),
        search: search.join("\n"),
    }
}

/// One session row.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SessionEntryRow {
    /// Session id.
    pub id: u32,
    /// Title.
    pub title: String,
    /// Title and state, for screen readers.
    pub label: String,
    /// Provider id, naming one of the tree's icons.
    pub agent: String,
    /// Shown in the reading pane.
    pub selected: bool,
    /// Finished or stopped while not being watched.
    pub attention: bool,
    /// Needs the user.
    pub waiting: bool,
    /// A turn is running.
    pub running: bool,
    /// Started by an automation.
    pub automated: bool,
    /// Time since the last activity.
    pub updated: String,
    /// A title request is running.
    pub title_pending: bool,
    /// The provider's session id can be copied.
    pub has_provider_id: bool,
    /// Lowercase title, for search.
    pub search: String,
}

/// One workspace folder.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct WorkspaceEntry {
    /// Workspace id.
    pub id: u32,
    /// Position among all workspaces.
    pub index: u32,
    /// Display name.
    pub name: String,
    /// Lowercase name and folder name, for search.
    pub search: String,
    /// Its sessions are folded away.
    pub collapsed: bool,
    /// A custom icon is set.
    pub has_icon: bool,
    /// Icon as SVG.
    pub icon_svg: String,
    /// Icon image path, in place of `icon_svg`.
    pub icon_image: Option<String>,
    /// Sessions waiting for the user.
    pub attention: u32,
    /// Sessions running.
    pub running: u32,
    /// "Show in Finder" or the platform's wording.
    pub reveal_label: String,
    /// Visible sessions.
    pub sessions: Vec<SessionEntryRow>,
}

/// What the session tree shows.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct TreeState {
    /// Provider marks, sent once rather than with every row.
    pub icons: Vec<FilterEntry>,
    /// Folder workspaces.
    pub workspaces: Vec<WorkspaceEntry>,
}

fn id32(id: u64) -> u32 {
    u32::try_from(id).unwrap_or(u32::MAX)
}

fn session_row(
    store: Store,
    workspace: WorkspaceModel,
    entry: SessionEntry,
) -> Option<SessionEntryRow> {
    let model = entry.model;
    let meta = model.meta.get();
    let listed = !meta.archived
        && meta.bot_id.is_none()
        && (!meta.draft || !model.draft.with(|draft| draft.is_empty()));
    if !listed {
        return None;
    }
    let attention = model.attention.get();
    let state = if attention {
        tr("waiting for you", "等待你处理")
    } else {
        match meta.status {
            SessionStatus::Running => tr("working", "运行中"),
            SessionStatus::WaitingPermission => tr("waiting for approval", "等待审批"),
            SessionStatus::Idle => tr("idle", "空闲"),
        }
    };
    Some(SessionEntryRow {
        id: id32(entry.id),
        label: format!("{} ({state})", meta.title),
        agent: meta.provider.as_str().to_owned(),
        selected: store.active_workspace() == Some(workspace)
            && workspace.active.get() == Some(entry.id),
        attention,
        waiting: attention || meta.status == SessionStatus::WaitingPermission,
        running: meta.status == SessionStatus::Running,
        automated: meta.automation_id.is_some(),
        updated: format_relative_time(meta.updated_at),
        title_pending: model.title_pending.get(),
        has_provider_id: meta.session_id.is_some(),
        search: meta.title.to_lowercase(),
        title: meta.title.clone(),
    })
}

fn workspace_entry(store: Store, workspace: WorkspaceModel, index: usize) -> WorkspaceEntry {
    let entries = workspace.sessions.get();
    let mut attention = 0;
    let mut running = 0;
    for entry in &entries {
        let meta = entry.model.meta.get();
        if meta.bot_id.is_some() {
            continue;
        }
        if entry.model.attention.get() || meta.status == SessionStatus::WaitingPermission {
            attention += 1;
        }
        if !entry.model.attention.get() && meta.status == SessionStatus::Running {
            running += 1;
        }
    }
    let (icon_svg, icon_image, has_icon) = match workspace.icon.get() {
        WorkspaceIcon::BuiltIn(id) => (builtin_icon_info(&id).2.to_owned(), None, true),
        WorkspaceIcon::Image(path) => (String::new(), Some(path), true),
        WorkspaceIcon::None => (FOLDER.to_owned(), None, false),
    };
    let (reveal_en, reveal_zh) = reveal_label_en_zh(try_os());
    let name = workspace_display_name(&workspace);
    WorkspaceEntry {
        id: id32(workspace.id),
        index: id32(index as u64),
        search: format!(
            "{}\n{}",
            name.to_lowercase(),
            workspace_folder_name(&workspace).to_lowercase()
        ),
        name,
        collapsed: workspace.collapsed.get(),
        has_icon,
        icon_svg,
        icon_image,
        attention,
        running,
        reveal_label: tr(reveal_en, reveal_zh),
        sessions: entries
            .into_iter()
            .filter_map(|entry| session_row(store, workspace, entry))
            .collect(),
    }
}

/// Runs `command` for a workspace that still exists.
fn with_workspace(id: u32, command: impl FnOnce(Store, WorkspaceModel)) {
    let store = store();
    if let Some(workspace) = store.workspace_by_id(u64::from(id)) {
        command(store, workspace);
    }
}

fn session_entry(workspace: WorkspaceModel, id: u32) -> Option<SessionEntry> {
    workspace
        .sessions
        .with_untracked(|rows| rows.iter().copied().find(|entry| entry.id == u64::from(id)))
}

/// Runs `command` for a bot that still exists.
fn with_bot(id: u32, command: impl FnOnce(Store, u64)) {
    command(store(), u64::from(id));
}

/// Directory pane state and commands.
#[module]
pub struct Sidebar;

#[module]
impl Sidebar {
    /// The pane's live state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<DirectoryState> {
        let store = store();
        let directory = crate::ui::rail_directory(store);
        let folded = crate::ui::directory_folded(store);
        let automation = crate::ui::automation_filter(store);
        let provider = crate::ui::provider_filter(store);
        computed(move || DirectoryState {
            page: match directory.get() {
                Some(Directory::Sessions) => "sessions",
                Some(Directory::Schedule) => "schedule",
                Some(Directory::Bots) => "bots",
                Some(Directory::Usage) => "usage",
                None => "",
            }
            .to_owned(),
            folded: folded.get(),
            width: f64::from(store.sidebar_width_signal().get()),
            has_project: store
                .active_workspace()
                .is_some_and(|workspace| workspace.bot_owner.is_none()),
            focus_search: store.sidebar_search_focus_request_signal().get(),
            bots: store
                .bots_signal()
                .get()
                .iter()
                .map(|bot| bot_entry(store, bot))
                .collect(),
            automations: store.automations_signal().with(|rows| {
                rows.iter()
                    .map(|task| FilterEntry {
                        id: task.id.to_string(),
                        name: task.name.clone(),
                        icon: String::new(),
                    })
                    .collect()
            }),
            automation: automation
                .get()
                .map_or_else(String::new, |id| id.to_string()),
            providers: store.quotas_signal().with(|rows| {
                rows.iter()
                    .map(|quota| FilterEntry {
                        id: quota.provider.as_str().to_owned(),
                        name: quota.provider.display_name().to_owned(),
                        icon: peno_provider_icons::svg(quota.provider.as_str())
                            .expect("every ProviderKind has a bundled provider icon")
                            .to_owned(),
                    })
                    .collect()
            }),
            provider: provider
                .get()
                .map_or_else(String::new, |kind| kind.as_str().to_owned()),
            loading_usage: store.quota_refreshing_signal().get(),
        })
    }

    /// The session tree's live state.
    pub fn tree(_cx: &mut ModuleCx) -> Memo<TreeState> {
        let store = store();
        computed(move || TreeState {
            icons: crate::agent::provider::ALL_PROVIDERS
                .iter()
                .map(|kind| FilterEntry {
                    id: kind.as_str().to_owned(),
                    name: kind.display_name().to_owned(),
                    icon: peno_provider_icons::svg(kind.as_str())
                        .expect("every ProviderKind has a bundled provider icon")
                        .to_owned(),
                })
                .collect(),
            workspaces: store
                .workspaces_signal()
                .get()
                .into_iter()
                .enumerate()
                .filter(|(_, workspace)| workspace.bot_owner.is_none())
                .map(|(index, workspace)| workspace_entry(store, workspace, index))
                .collect(),
        })
    }

    /// Opens the folder picker.
    pub fn open_folder(_cx: &mut ModuleCx) {
        store().open_folder_dialog();
    }

    /// Folds or unfolds one workspace.
    pub fn set_collapsed(workspace: u32, collapsed: bool, _cx: &mut ModuleCx) {
        store().set_workspace_collapsed(u64::from(workspace), collapsed);
    }

    /// Folds or unfolds every workspace.
    pub fn set_all_collapsed(collapsed: bool, _cx: &mut ModuleCx) {
        store().set_all_workspaces_collapsed(collapsed);
    }

    /// Starts a session in a workspace.
    pub fn new_session_in(workspace: u32, _cx: &mut ModuleCx) {
        with_workspace(workspace, |store, workspace| {
            store.new_session_in_workspace(workspace);
        });
    }

    /// Opens the rename dialog of a workspace.
    pub fn rename_workspace(workspace: u32, _cx: &mut ModuleCx) {
        store()
            .rename_target()
            .set(Some(RenameTarget::Workspace(u64::from(workspace))));
    }

    /// Opens a workspace's settings.
    pub fn workspace_settings(workspace: u32, _cx: &mut ModuleCx) {
        store().open_workspace_settings(u64::from(workspace));
    }

    /// Shows a workspace folder in the file manager.
    pub fn reveal_workspace(workspace: u32, _cx: &mut ModuleCx) {
        with_workspace(workspace, |_, workspace| {
            let path = workspace.path.get_untracked().to_string();
            spawn(async move {
                let _ = reveal_path(path).await;
            });
        });
    }

    /// Asks before removing a workspace.
    pub fn remove_workspace(workspace: u32, _cx: &mut ModuleCx) {
        with_workspace(workspace, |store, workspace| {
            store.confirm_remove_workspace(workspace);
        });
    }

    /// Shows a session.
    pub fn select_session(workspace: u32, session: u32, _cx: &mut ModuleCx) {
        with_workspace(workspace, |store, workspace| {
            store.select_in_workspace(workspace, u64::from(session));
        });
    }

    /// Opens the rename dialog of a session.
    pub fn rename_session(workspace: u32, session: u32, _cx: &mut ModuleCx) {
        store().rename_target().set(Some(RenameTarget::Session(
            u64::from(workspace),
            u64::from(session),
        )));
    }

    /// Asks the agent for a new title. A failure closes the menu through the
    /// pending flag, like a success.
    pub fn regenerate_title(workspace: u32, session: u32, _cx: &mut ModuleCx) {
        with_workspace(workspace, |store, workspace| {
            spawn(async move {
                let _ = store
                    .regenerate_session_title(workspace, u64::from(session))
                    .await;
            });
        });
    }

    /// Copies the provider's session id.
    pub fn copy_session_id(session: u32, _cx: &mut ModuleCx) {
        let store = store();
        let id = store.workspaces_signal().with_untracked(|workspaces| {
            workspaces.iter().find_map(|workspace| {
                session_entry(*workspace, session)
                    .and_then(|entry| entry.model.meta.with_untracked(|m| m.session_id.clone()))
            })
        });
        if let Some(id) = id {
            drop(set_clipboard_text(id));
        }
    }

    /// Asks before deleting a session.
    pub fn delete_session(workspace: u32, session: u32, _cx: &mut ModuleCx) {
        with_workspace(workspace, |store, workspace| {
            if let Some(entry) = session_entry(workspace, session) {
                store.confirm_delete_session_in(workspace, entry.model);
            }
        });
    }

    /// Hides the pane.
    pub fn fold(_cx: &mut ModuleCx) {
        crate::ui::directory_folded(store()).set(true);
    }

    /// The search field took the focus; the pane shows again.
    pub fn search_focused(_cx: &mut ModuleCx) {
        let store = store();
        store.clear_sidebar_search_focus_request();
        crate::ui::directory_folded(store).set(false);
    }

    /// Saves the dragged width.
    pub fn set_width(width: f64, _cx: &mut ModuleCx) {
        store().set_sidebar_width(width as f32);
    }

    /// Starts a session, or opens a folder when none is open.
    pub fn start_session(_cx: &mut ModuleCx) {
        let store = store();
        let has_project = store
            .active_workspace()
            .is_some_and(|workspace| workspace.bot_owner.is_none());
        if has_project {
            store.new_session();
        } else {
            store.open_folder_dialog();
        }
    }

    /// Opens the editor for a new bot.
    pub fn new_bot(_cx: &mut ModuleCx) {
        store().open_new_bot();
    }

    /// Opens a bot's chat, or its settings when it cannot be opened.
    pub fn open_bot(id: u32, _cx: &mut ModuleCx) {
        with_bot(id, |store, id| {
            spawn(async move {
                if !store.open_bot(id).await {
                    store.open_bot_settings(id);
                }
            });
        });
    }

    /// Opens a bot's settings.
    pub fn bot_settings(id: u32, _cx: &mut ModuleCx) {
        with_bot(id, |store, id| store.open_bot_settings(id));
    }

    /// Filters the automations page; empty shows all.
    pub fn select_automation(id: String, _cx: &mut ModuleCx) {
        crate::ui::automation_filter(store()).set(id.parse().ok());
    }

    /// Filters the usage page; empty shows all.
    pub fn select_provider(id: String, _cx: &mut ModuleCx) {
        crate::ui::provider_filter(store()).set(ProviderKind::from_name(&id));
    }

    /// Shows what dropping the dragged items on the pane would do.
    pub fn drag_enter(uris: Vec<String>, links: Vec<String>, _cx: &mut ModuleCx) {
        let store = store();
        if store.folder_drop_blocked() {
            store.clear_folder_drop_preview();
            return;
        }
        store.set_folder_drop_preview(folder_drop_preview_for(
            classify_folder_drop(&uris, &links, false),
            FolderDropPreviewStyle::SidebarWorkspaces,
        ));
    }

    /// The drag left the pane.
    pub fn drag_leave(_cx: &mut ModuleCx) {
        store().schedule_folder_drop_leave();
    }

    /// Adds dropped folders as workspaces.
    pub fn drop(uris: Vec<String>, links: Vec<String>, has_files: bool, _cx: &mut ModuleCx) {
        let store = store();
        store.clear_folder_drop_preview();
        handle_folder_drop(store, classify_folder_drop(&uris, &links, has_files));
    }
}
