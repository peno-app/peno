//! Directory pane state and commands.

use nsh_core::element::computed;
use nsh_core::prelude::*;

use super::store;
use crate::agent::provider::ProviderKind;
use crate::state::workspace_drop::{
    FolderDropPreviewStyle, classify_folder_drop, folder_drop_preview_for, handle_folder_drop,
};
use crate::state::{Bot, SessionStatus, Store};
use crate::ui::{Directory, avatar_markup, format_relative_time};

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
