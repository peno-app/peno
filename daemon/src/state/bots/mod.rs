//! Bots: local agent identities, their home files and per-bot chats.

mod file;
pub mod model;
mod prompt;

use std::path::Path;
use std::path::PathBuf;

pub use model::{
    Bot, BotId, BotInput, BotSessionRef, BotSettingsTarget, default_bot_avatar, is_bot_avatar,
};
pub use prompt::{BOT_DOC_MAX_CHARS, strip_bot_preamble};

pub const BOT_SUMMARY_MAX_CHARS: usize = 280;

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
        settings.set_silent(Some(BotSettingsTarget::New));
    }

    pub fn open_bot_settings(&self, id: BotId) {
        if self.bot(id).is_some() {
            let settings = self.bot_settings_signal();
            settings.set_silent(Some(BotSettingsTarget::Bot(id)));
        }
    }

    pub fn close_bot_settings(&self) {
        let settings = self.bot_settings_signal();
        settings.set_silent(None);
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

    fn validate_bot_input(&self, id: Option<BotId>, input: &BotInput) -> Result<String, String> {
        let existing = id.and_then(|id| self.bot(id));
        let name = validate_bot_name(&input.name)?;
        validate_bot_summary(&input.summary)?;
        let workspace_path = input.workspace_path.trim();
        if !workspace_path.is_empty()
            && self.workspace_by_path(workspace_path).is_none()
            && !existing
                .as_ref()
                .is_some_and(|bot| bot.workspace_path.trim() == workspace_path)
        {
            return Err(tr(
                "The selected workspace is not open.",
                "所选工作区尚未打开。",
            ));
        }
        let Some(kind) = ProviderKind::from_name(&input.provider) else {
            return Err(tr("Pick a valid agent.", "请选择有效的智能体。"));
        };
        if !self.is_agent_available(kind)
            && !existing
                .as_ref()
                .is_some_and(|bot| bot.provider == input.provider)
        {
            return Err(tr(
                "The selected agent is not available.",
                "所选智能体当前不可用。",
            ));
        }
        let Some(permission) = PermissionMode::from_name(&input.permission_mode) else {
            return Err(tr(
                "Pick a valid permission mode.",
                "请选择有效的权限模式。",
            ));
        };
        let modes = provider::provider(kind).permission_modes();
        if !modes.is_empty() && !modes.contains(&permission) {
            return Err(tr(
                "This agent does not support the selected permission mode.",
                "该智能体不支持所选权限模式。",
            ));
        }
        Ok(name)
    }

    /// All non-archived Home chats belonging to a bot.
    fn bot_home_sessions(&self, bot_id: BotId) -> Vec<SessionModel> {
        let workspaces = self
            .workspaces_signal()
            .with_untracked(|list| list.to_vec());
        let mut sessions = Vec::new();
        for workspace in workspaces {
            for entry in workspace.sessions.with_untracked(|list| list.clone()) {
                let is_home = entry.model.meta.with_untracked(|meta| {
                    meta.bot_id == Some(bot_id) && meta.bot_home && !meta.archived
                });
                if is_home {
                    sessions.push(entry.model);
                }
            }
        }
        sessions
    }

    /// Drop the session process so the next turn respawns with the new config.
    fn reset_session_process(&self, session_id: SessionId) {
        self.inner.with(|i| {
            let generation = i.next_generation;
            i.next_generation += 1;
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return;
            };
            rt.generation = generation;
            rt.process = None;
            rt.session_ready = false;
            rt.spawned_effort = None;
            rt.spawned_permission_mode = None;
            rt.pending_model = None;
            rt.current_turn_id = None;
            super::permission::reset_permission_runtime(rt);
        });
    }

    /// Stop every live turn and drop queued prompts when a bot is turned off.
    fn stop_bot_sessions(&self, bot_id: BotId) {
        for session in self.bot_sessions(bot_id) {
            let model = session.entry.model;
            model.queue.set(Vec::new());
            model.queue_paused.set(false);
            self.inner.with(|i| {
                if let Some(rt) = i.runtime.get_mut(&model.id) {
                    rt.pending_texts.clear();
                    rt.permission_retry_on_idle = false;
                }
            });
            if model.meta.get_untracked().status != SessionStatus::Idle {
                self.stop_session(model.id);
            }
        }
    }

    /// Keep every bot Home chat in step with the bot's saved defaults.
    fn sync_home_chat_with_bot(&self, bot: &Bot, previous: Option<&Bot>) {
        let Some(kind) = bot.provider_kind() else {
            return;
        };
        let desired_permission = bot.permission();
        let desired_effort = bot.effort.clone();
        for model in self.bot_home_sessions(bot.id) {
            let session_id = model.id;
            let meta = model.meta.get_untracked();
            if previous.is_some_and(|previous| previous.name != bot.name) {
                model.meta.update(|m| {
                    m.title = bot.name.clone();
                    m.title_source = TitleSource::User;
                    m.title_stage = TitleStage::Refined;
                });
            }
            if meta.provider != kind {
                let reset = self.inner.with(|i| {
                    let generation = i.next_generation;
                    i.next_generation += 1;
                    let Some(rt) = i.runtime.get_mut(&session_id) else {
                        return false;
                    };
                    rt.provider = provider::provider(kind);
                    rt.process = None;
                    rt.reducer = Reducer::new();
                    rt.allowed_tools.clear();
                    rt.pending_model = None;
                    rt.pending_texts.clear();
                    rt.current_turn_id = None;
                    rt.session_ready = false;
                    rt.spawned_effort = None;
                    rt.spawned_permission_mode = None;
                    super::permission::reset_permission_runtime(rt);
                    rt.catalog_source = CatalogSource::None;
                    rt.awaiting_default_model = true;
                    rt.generation = generation;
                    true
                });
                model.meta.update(|m| {
                    m.provider = kind;
                    m.model = bot.model.clone();
                    m.permission_mode = desired_permission;
                    m.session_id = None;
                    m.context_tokens = None;
                    m.context_window = None;
                    m.context_ratio = None;
                });
                model.models.set(Vec::new());
                model.models_loaded.set(false);
                model
                    .permission_modes
                    .set(provider::provider(kind).permission_modes().to_vec());
                model.permission.set(None);
                let mut effort_state = provider::provider(kind).default_effort_state();
                if let Some(effort) = desired_effort.clone()
                    && (effort_state.options.is_empty() || effort_state.supports(&effort))
                {
                    effort_state.selected = Some(effort);
                }
                model.effort.set(effort_state);
                if reset {
                    self.seed_session_from_catalog(model, kind);
                    self.ensure_agent_models_loaded(kind);
                }
                continue;
            }
            let model_changed = match (&meta.model, &bot.model) {
                (_, Some(desired)) => meta
                    .model
                    .as_ref()
                    .is_none_or(|current| !current.same_model(desired)),
                (None, None) => false,
                (Some(_), None) => previous.is_some_and(|previous| previous.model.is_some()),
            };
            if model_changed {
                if let Some(chosen) = bot.model.clone() {
                    self.set_session_model(session_id, chosen);
                } else {
                    self.reset_session_process(session_id);
                    self.inner.with(|i| {
                        if let Some(rt) = i.runtime.get_mut(&session_id) {
                            rt.awaiting_default_model = true;
                        }
                    });
                    model.meta.update(|m| {
                        m.model = None;
                        m.context_window = None;
                    });
                    self.seed_session_from_catalog(model, kind);
                }
            }
            let current_effort = model.effort.get_untracked().selected;
            if current_effort != desired_effort {
                let state = model.effort.get_untracked();
                let supported = match &desired_effort {
                    Some(id) => state.options.is_empty() || state.supports(id),
                    None => true,
                };
                let next = if supported {
                    desired_effort.clone()
                } else {
                    None
                };
                let config_id = state.config_id.clone();
                model.effort.update(|state| state.selected = next.clone());
                if provider::provider(kind).effort_in_launch_args() || next.is_none() {
                    self.reset_session_process(session_id);
                } else if let Some(effort) = next.as_deref() {
                    let send = self.inner.with(|i| {
                        let rt = i.runtime.get(&session_id)?;
                        let process = rt.process.clone()?;
                        if rt.provider.defers_effort_until_session() && !rt.session_ready {
                            return None;
                        }
                        let stored_id = rt
                            .model
                            .meta
                            .get_untracked()
                            .session_id
                            .or_else(|| rt.reducer.session_id().map(str::to_owned));
                        let line = rt.provider.set_reasoning_effort_line(
                            stored_id.as_deref(),
                            config_id.as_deref(),
                            effort,
                        )?;
                        Some((process, line))
                    });
                    if let Some((process, line)) = send {
                        process.send_line(line);
                    }
                }
            }
            let meta = model.meta.get_untracked();
            if meta.permission_mode != desired_permission {
                model
                    .meta
                    .update(|m| m.permission_mode = desired_permission);
                if desired_permission == PermissionMode::FullAccess
                    && model
                        .permission
                        .get_untracked()
                        .is_some_and(|pending| pending.kind == PermissionKind::Approval)
                {
                    self.respond_permission(session_id, PermissionDecision::AllowOnce);
                }
                self.send_permission_mode_if_needed(session_id);
            }
        }
    }

    /// Create (`id == None`) or update a bot and write its home Markdown files.
    pub fn save_bot(&self, id: Option<BotId>, input: &BotInput) -> Result<BotId, String> {
        let previous = id.and_then(|id| self.bot(id));
        let name = self.validate_bot_input(id, input)?;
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
            file::write_docs(
                &dir,
                bot_id,
                &[
                    (file::SOUL_FILE, input.soul.as_str()),
                    (file::MEMORY_FILE, input.memory.as_str()),
                ],
            )
            .map_err(|error| {
                if crate::i18n::chinese() {
                    format!("无法写入 Bot 文件：{error}")
                } else {
                    format!("Couldn't write bot files: {error}")
                }
            })?;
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
        if let Some(bot) = self.bot(bot_id) {
            self.sync_home_chat_with_bot(&bot, previous.as_ref());
            let disabled =
                previous.as_ref().is_some_and(|previous| previous.enabled) && !bot.enabled;
            if disabled {
                self.stop_bot_sessions(bot_id);
            }
        }
        self.save_bots();
        self.save_state();
        Ok(bot_id)
    }

    fn bot_home_dir(&self, id: BotId) -> PathBuf {
        if let Some(dir) = self.inner.with(|i| i.data_dir.clone()) {
            file::home_dir(&dir, id)
        } else {
            std::env::temp_dir()
                .join(format!("nsh-peno-bots-{}", std::process::id()))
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
                workspace.path.set(SharedString::from(target_text));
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
                workspace
                    .name
                    .set(Some(SharedString::from(bot.name.clone())));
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
            None,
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
            for entry in &entries {
                i.runtime.remove(&entry.id);
            }
        });
        for entry in &entries {
            entry.model.dispose();
        }
        self.workspaces_signal()
            .update(|list| list.retain(|candidate| candidate.id != workspace.id));
        workspace.dispose();
        let active = self.active_workspace_signal();
        if let Some(active_index) = active.get_untracked() {
            if active_index == index {
                let next = self.workspaces_signal().with_untracked(|list| {
                    list.iter()
                        .position(|candidate| candidate.bot_owner.is_none())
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
        self.bots_signal()
            .update(|list| list.retain(|bot| bot.id != id));
        let workspaces = self.workspaces_signal().with_untracked(|list| list.clone());
        let mut removed_active = false;
        for workspace in workspaces {
            if workspace.bot_owner == Some(id) {
                if self
                    .active_workspace()
                    .is_some_and(|active| active.id == workspace.id)
                {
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
        self.register_background_session_in(workspace, entry);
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
        let home = self.bot_home_dir(bot_id);
        let _ = std::fs::create_dir_all(&home);
        let home = std::fs::canonicalize(&home).unwrap_or(home);
        prompt::build_turn_prompt(&bot, &home, &soul, &memory, text)
    }
}

fn validate_bot_name(raw: &str) -> Result<String, String> {
    let name = raw.trim().to_owned();
    if name.is_empty() {
        return Err(tr("Enter a bot name.", "请输入 Bot 名称。"));
    }
    if name.chars().count() > 64 {
        return Err(tr(
            "Bot names must be 64 characters or fewer.",
            "Bot 名称不能超过 64 个字符。",
        ));
    }
    if name.chars().any(char::is_control) {
        return Err(tr(
            "Bot names cannot contain line breaks or control characters.",
            "Bot 名称不能包含换行或控制字符。",
        ));
    }
    Ok(name)
}

fn validate_bot_summary(raw: &str) -> Result<(), String> {
    if raw.trim().chars().count() > BOT_SUMMARY_MAX_CHARS {
        return Err(tr(
            "Bot summaries must be 280 characters or fewer.",
            "Bot 简介不能超过 280 个字符。",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_rejects_control_names_and_long_summaries() {
        assert_eq!(validate_bot_name(" Scout ").unwrap(), "Scout");
        assert!(validate_bot_name("Bad\nName").is_err());
        assert!(validate_bot_name("Bad\tName").is_err());
        assert!(validate_bot_name(&"x".repeat(65)).is_err());
        assert!(validate_bot_summary("ok").is_ok());
        assert!(validate_bot_summary(&"x".repeat(BOT_SUMMARY_MAX_CHARS)).is_ok());
        assert!(validate_bot_summary(&"x".repeat(BOT_SUMMARY_MAX_CHARS + 1)).is_err());
    }
}
