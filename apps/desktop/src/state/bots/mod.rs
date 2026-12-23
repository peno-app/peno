//! Bots: local agent identities, their home files and per-bot chats.

mod file;
mod model;
mod prompt;

use std::path::Path;
use std::path::PathBuf;

pub use model::{
    Bot, BotId, BotInput, BotSessionRef, BotSettingsTarget, default_bot_avatar, is_bot_avatar,
};
pub use prompt::{BOT_DOC_MAX_CHARS, strip_bot_preamble};

use super::helpers::now_unix_millis;
use super::*;

pub(super) fn load_bots_file(dir: &Path) -> Vec<Bot> {
    file::load_from(dir).bots
}

pub fn default_bot_soul(name: &str, summary: &str) -> String {
    file::default_soul(name, summary)
}

pub fn default_bot_memory() -> String {
    file::default_memory()
}

impl Store {
    pub fn bots_signal(&self) -> Signal<Vec<Bot>> {
        self.inner.with(|i| i.bots)
    }

    pub fn bot(&self, id: BotId) -> Option<Bot> {
        self.bots_signal()
            .with_untracked(|list| list.iter().find(|bot| bot.id == id).cloned())
    }

    /// The avatar a newly created bot will receive unless changed.
    pub fn suggested_bot_avatar(&self) -> String {
        let id = self.inner.with(|i| i.next_bot_id);
        default_bot_avatar(id).to_owned()
    }

    pub fn bot_settings_signal(&self) -> Signal<Option<BotSettingsTarget>> {
        self.inner.with(|i| i.bot_settings)
    }

    pub fn open_new_bot(&self) {
        let settings = self.bot_settings_signal();
        settings.set(Some(BotSettingsTarget::New));
    }

    pub fn open_bot_settings(&self, id: BotId) {
        if self.bot(id).is_some() {
            let settings = self.bot_settings_signal();
            settings.set(Some(BotSettingsTarget::Bot(id)));
        }
    }

    pub fn close_bot_settings(&self) {
        let settings = self.bot_settings_signal();
        settings.set(None);
    }

    /// The bot's `SOUL.md` and `MEMORY.md` contents (empty when unreadable).
    pub fn bot_docs(&self, id: BotId) -> (String, String) {
        let Some(dir) = self.inner.with(|i| i.data_dir.clone()) else {
            return (String::new(), String::new());
        };
        (
            file::read_doc(&dir, id, file::SOUL_FILE),
            file::read_doc(&dir, id, file::MEMORY_FILE),
        )
    }

    fn save_bots(&self) {
        let dir = self.inner.with(|i| i.data_dir.clone());
        let Some(dir) = dir else { return };
        let bots = self.bots_signal().with_untracked(|list| list.clone());
        if let Err(error) = file::save_to(&dir, &bots) {
            log::warn!("Failed to save {}: {error}", file::BOTS_FILE);
        }
    }

    fn validate_bot_input(&self, input: &BotInput) -> Result<String, String> {
        let name = input.name.trim().to_owned();
        if name.is_empty() {
            return Err(tr("Enter a bot name.", "请输入 Bot 名称。"));
        }
        if name.chars().count() > 64 {
            return Err(tr(
                "Bot names must be 64 characters or fewer.",
                "Bot 名称不能超过 64 个字符。",
            ));
        }
        let workspace_path = input.workspace_path.trim();
        if !workspace_path.is_empty() && self.workspace_by_path(workspace_path).is_none() {
            return Err(tr(
                "The selected workspace is not open.",
                "所选工作区尚未打开。",
            ));
        }
        let Some(kind) = ProviderKind::from_name(&input.provider) else {
            return Err(tr("Pick a valid agent.", "请选择有效的智能体。"));
        };
        if !self.is_agent_available(kind) {
            return Err(tr(
                "The selected agent is not available.",
                "所选智能体当前不可用。",
            ));
        }
        let Some(permission) = PermissionMode::from_name(&input.permission_mode) else {
            return Err(tr("Pick a valid permission mode.", "请选择有效的权限模式。"));
        };
        if !provider::provider(kind)
            .permission_modes()
            .contains(&permission)
        {
            return Err(tr(
                "This agent does not support the selected permission mode.",
                "该智能体不支持所选权限模式。",
            ));
        }
        Ok(name)
    }

    /// Create (`id == None`) or update a bot and write its home Markdown files.
    pub fn save_bot(&self, id: Option<BotId>, input: &BotInput) -> Result<BotId, String> {
        let name = self.validate_bot_input(input)?;
        let now = now_unix_millis();
        let workspace_path = input.workspace_path.trim().to_owned();
        let summary = input.summary.trim().to_owned();
        let model = input.model.clone().filter(|model| !model.id.is_empty());
        let effort = input
            .effort
            .as_deref()
            .map(str::trim)
            .filter(|effort| !effort.is_empty())
            .map(str::to_owned);
        let bot_id = match id {
            Some(id) => {
                let exists = self
                    .bots_signal()
                    .with_untracked(|list| list.iter().any(|bot| bot.id == id));
                if !exists {
                    return Err(tr("This bot no longer exists.", "该 Bot 已不存在。"));
                }
                id
            }
            None => self.inner.with(|i| {
                let id = i.next_bot_id;
                i.next_bot_id += 1;
                id
            }),
        };
        let avatar = if is_bot_avatar(&input.avatar) {
            input.avatar.clone()
        } else {
            default_bot_avatar(bot_id).to_owned()
        };
        if let Some(dir) = self.inner.with(|i| i.data_dir.clone()) {
            let write = |doc: &str, content: &str| -> Result<(), String> {
                file::write_doc(&dir, bot_id, doc, content).map_err(|error| {
                    if crate::i18n::chinese() {
                        format!("无法写入 {doc}：{error}")
                    } else {
                        format!("Couldn't write {doc}: {error}")
                    }
                })
            };
            write(file::SOUL_FILE, &input.soul)?;
            write(file::MEMORY_FILE, &input.memory)?;
        }
        match id {
            Some(id) => {
                self.bots_signal().update(|list| {
                    if let Some(bot) = list.iter_mut().find(|bot| bot.id == id) {
                        bot.name = name;
                        bot.summary = summary;
                        bot.avatar = avatar;
                        bot.workspace_path = workspace_path;
                        bot.provider = input.provider.clone();
                        bot.model = model;
                        bot.effort = effort;
                        bot.permission_mode = input.permission_mode.clone();
                        bot.enabled = input.enabled;
                        bot.updated_at = now;
                    }
                });
            }
            None => {
                self.bots_signal().update(|list| {
                    list.push(Bot {
                        id: bot_id,
                        name,
                        summary,
                        avatar,
                        workspace_path,
                        provider: input.provider.clone(),
                        model,
                        effort,
                        permission_mode: input.permission_mode.clone(),
                        enabled: input.enabled,
                        created_at: now,
                        updated_at: now,
                    });
                });
            }
        }
        self.sync_bot_workspace(bot_id);
        self.save_bots();
        self.save_state();
        Ok(bot_id)
    }

    fn bot_home_dir(&self, id: BotId) -> PathBuf {
        if let Some(dir) = self.inner.with(|i| i.data_dir.clone()) {
            file::home_dir(&dir, id)
        } else {
            std::env::temp_dir()
                .join(format!("nsh-agent-ide-bots-{}", std::process::id()))
                .join(id.to_string())
        }
    }

    /// Working directory for a bot's Home chat: its bound workspace when set,
    /// otherwise its own home folder.
    pub(super) fn bot_effective_cwd(&self, bot: &Bot) -> PathBuf {
        let bound = bot.workspace_path.trim();
        if !bound.is_empty() && Path::new(bound).is_dir() {
            return std::fs::canonicalize(bound).unwrap_or_else(|_| PathBuf::from(bound));
        }
        let home = self.bot_home_dir(bot.id);
        let _ = std::fs::create_dir_all(&home);
        std::fs::canonicalize(&home).unwrap_or(home)
    }

    /// Ensure the bot's hidden home workspace exists, is named after it and
    /// points at its effective working directory.
    pub(super) fn sync_bot_workspace(&self, bot_id: BotId) -> Option<WorkspaceModel> {
        let bot = self.bot(bot_id)?;
        let target = self.bot_effective_cwd(&bot);
        let _ = std::fs::create_dir_all(&target);
        let target = std::fs::canonicalize(&target).unwrap_or(target);
        let target_text = target.to_string_lossy().into_owned();
        if let Some(workspace) = self.bot_workspace(bot_id) {
            let current = workspace.path.with_untracked(|path| path.to_string());
            if current != target_text {
                workspace
                    .path
                    .set(SharedString::from(target_text));
                self.refresh_git_checkout(workspace);
                let entries = workspace.sessions.with_untracked(|list| list.clone());
                for entry in entries {
                    self.inner.with(|i| {
                        if let Some(runtime) = i.runtime.get_mut(&entry.id) {
                            runtime.cwd = target.clone();
                            // The provider process still runs in the old
                            // directory; the next turn must respawn there.
                            runtime.process = None;
                            runtime.session_ready = false;
                            runtime.spawned_effort = None;
                            runtime.spawned_permission_mode = None;
                        }
                    });
                }
            }
            let name_changed = workspace
                .name
                .with_untracked(|name| name.as_deref() != Some(bot.name.as_str()));
            if name_changed {
                workspace.name.set(Some(SharedString::from(bot.name.clone())));
            }
            return Some(workspace);
        }
        self.push_workspace(
            target,
            Vec::new(),
            false,
            WorkspaceIcon::None,
            Some(bot.name.clone()),
            true,
            Some(bot_id),
        );
        self.bot_workspace(bot_id)
    }

    fn remove_bot_workspace(&self, workspace: WorkspaceModel) {
        let Some(index) = self.workspaces_signal().with_untracked(|list| {
            list.iter()
                .position(|candidate| candidate.id == workspace.id)
        }) else {
            return;
        };
        let entries = workspace.sessions.with_untracked(|list| list.clone());
        self.inner.with(|i| {
            for entry in entries {
                i.runtime.remove(&entry.id);
            }
        });
        self.workspaces_signal()
            .update(|list| list.retain(|candidate| candidate.id != workspace.id));
        let active = self.active_workspace_signal();
        if let Some(active_index) = active.get_untracked() {
            if active_index == index {
                let next = self.workspaces_signal().with_untracked(|list| {
                    list.iter()
                        .position(|candidate| candidate.bot_owner.is_none())
                        .or_else(|| (!list.is_empty()).then_some(index.min(list.len() - 1)))
                });
                active.set(next);
            } else if active_index > index {
                active.set(Some(active_index - 1));
            }
        }
    }

    /// Delete a bot, its chats and its home folder.
    pub fn delete_bot(&self, id: BotId) {
        if self.bot(id).is_none() {
            return;
        }
        if matches!(
            self.bot_settings_signal().get_untracked(),
            Some(BotSettingsTarget::Bot(target)) if target == id
        ) {
            self.close_bot_settings();
        }
        self.bots_signal().update(|list| list.retain(|bot| bot.id != id));
        let workspaces = self
            .workspaces_signal()
            .with_untracked(|list| list.clone());
        let mut removed_active = false;
        for workspace in workspaces {
            if workspace.bot_owner == Some(id) {
                if self.active_workspace().is_some_and(|active| active.id == workspace.id) {
                    removed_active = true;
                }
                self.remove_bot_workspace(workspace);
            } else {
                let sessions: Vec<SessionId> = workspace.sessions.with_untracked(|list| {
                    list.iter()
                        .filter(|entry| {
                            entry
                                .model
                                .meta
                                .with_untracked(|meta| meta.bot_id == Some(id))
                        })
                        .map(|entry| entry.id)
                        .collect()
                });
                for session_id in sessions {
                    self.remove_session_entry(workspace, session_id);
                }
            }
        }
        if let Some(dir) = self.inner.with(|i| i.data_dir.clone()) {
            file::remove_home(&dir, id);
        }
        self.save_bots();
        if removed_active && self.active_workspace_index().is_some() {
            if let Some(index) = self.active_workspace_index() {
                self.activate_workspace(index, true);
            }
        } else {
            self.save_state();
        }
    }

    /// All non-archived sessions belonging to a bot, across open workspaces.
    pub fn bot_sessions(&self, bot_id: BotId) -> Vec<BotSessionRef> {
        let workspaces = self
            .workspaces_signal()
            .with_untracked(|list| list.iter().copied().enumerate().collect::<Vec<_>>());
        let mut chats = Vec::new();
        for (workspace_index, workspace) in workspaces {
            let entries = workspace.sessions.with_untracked(|list| list.clone());
            for entry in entries {
                let (is_bot, home, archived) = entry.model.meta.with_untracked(|meta| {
                    (meta.bot_id == Some(bot_id), meta.bot_home, meta.archived)
                });
                if is_bot && !archived {
                    chats.push(BotSessionRef {
                        workspace,
                        workspace_index,
                        entry,
                        home,
                    });
                }
            }
        }
        chats
    }

    /// Find the bot's existing Home chat, preferring its hidden home workspace.
    fn find_bot_home_session(&self, bot_id: BotId) -> Option<(WorkspaceModel, SessionId)> {
        let home = self.bot_workspace(bot_id);
        let mut workspaces = home.into_iter().collect::<Vec<_>>();
        for workspace in self.workspaces_signal().with_untracked(|list| list.clone()) {
            if workspace.bot_owner != Some(bot_id) {
                workspaces.push(workspace);
            }
        }
        for workspace in workspaces {
            let session_id = workspace.sessions.with_untracked(|list| {
                list.iter()
                    .find(|entry| {
                        entry.model.meta.with_untracked(|meta| {
                            meta.bot_id == Some(bot_id) && meta.bot_home && !meta.archived
                        })
                    })
                    .map(|entry| entry.id)
            });
            if let Some(session_id) = session_id {
                return Some((workspace, session_id));
            }
        }
        None
    }

    /// Find or create the bot's Home chat session.
    pub fn ensure_bot_home_session(&self, bot_id: BotId) -> Option<SessionId> {
        if let Some((_, session_id)) = self.find_bot_home_session(bot_id) {
            return Some(session_id);
        }
        let bot = self.bot(bot_id)?;
        let workspace = self.sync_bot_workspace(bot_id)?;
        let kind = bot.provider_kind()?;
        let permission = bot.permission();
        let cwd = PathBuf::from(workspace.path.get_untracked().as_ref());
        let entry = self.create_session_entry(
            &cwd,
            None,
            false,
            kind,
            Some(bot.name.clone()),
            TitleSource::User,
            TitleStage::Refined,
            now_unix_millis(),
            bot.model.clone(),
            bot.effort.clone(),
            Some(permission.as_str().to_owned()),
            None,
            None,
            false,
            false,
            false,
        );
        entry.model.meta.update(|meta| {
            meta.bot_id = Some(bot_id);
            meta.bot_home = true;
        });
        workspace.sessions.update(|list| list.push(entry));
        Some(entry.id)
    }

    /// Open a bot's single Home chat, creating it when missing.
    pub fn open_bot(&self, bot_id: BotId) -> bool {
        let Some(session_id) = self.ensure_bot_home_session(bot_id) else {
            return false;
        };
        let Some((workspace, _)) = self.find_bot_home_session(bot_id) else {
            return false;
        };
        self.select_in_workspace(workspace, session_id);
        true
    }

    /// Provider-bound prompt for a bot turn: preamble plus the user's text.
    pub fn bot_provider_text(&self, bot_id: BotId, text: &str) -> String {
        let Some(bot) = self.bot(bot_id) else {
            return text.to_owned();
        };
        let (soul, memory) = self.bot_docs(bot_id);
        prompt::build_turn_prompt(&bot, &soul, &memory, text)
    }
}
