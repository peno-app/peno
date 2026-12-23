//! Session lifecycle: creating, selecting, loading history and deleting sessions.

use super::titles::{items_title, session_title};
use super::helpers::now_unix_millis;
use super::*;

impl Store {
    /// New session (sidebar button): select the workspace's single draft
    /// session, refreshing an untouched empty draft to the current defaults.
    pub fn new_session(&self) {
        self.close_automations();
        let Some(workspace) = self.active_workspace() else {
            return;
        };
        if workspace.bot_owner.is_some() {
            return;
        }
        let kind = self.default_new_provider();
        let entry = self.new_session_in(workspace, kind);
        workspace.active.set(Some(entry.id));
        self.save_state();
    }

    /// New session in a specific project (the project row's "+"): makes that
    /// project active and selects its draft session.
    pub fn new_session_in_workspace(&self, workspace: WorkspaceModel) {
        self.close_automations();
        if workspace.bot_owner.is_some() {
            return;
        }
        let index = self
            .workspaces_signal()
            .with_untracked(|list| list.iter().position(|w| w.id == workspace.id));
        if let Some(index) = index {
            self.discard_leaving_workspace_draft(Some(index));
            self.active_workspace_signal().set(Some(index));
        }
        self.refresh_git_checkout(workspace);
        let kind = self.default_new_provider();
        let entry = self.new_session_in(workspace, kind);
        workspace.active.set(Some(entry.id));
        self.save_state();
    }

    pub(super) fn new_session_in(&self, workspace: WorkspaceModel, kind: ProviderKind) -> SessionEntry {
        // One draft per workspace: reuse a draft that already has composer
        // content, refresh an untouched empty draft to current defaults.
        let existing = workspace.sessions.with_untracked(|list| {
            list.iter()
                .copied()
                .find(|entry| {
                    entry.model.meta.with_untracked(|meta| meta.draft && !meta.archived)
                })
        });
        let mut active_was_draft = false;
        if let Some(entry) = existing {
            if !entry.model.draft.with_untracked(ComposerDraft::is_empty) {
                return entry;
            }
            active_was_draft = workspace.active.get_untracked() == Some(entry.id);
            self.remove_session_entry(workspace, entry.id);
        }
        let entry = self.create_draft_session_in(workspace, kind);
        if active_was_draft {
            workspace.active.set(Some(entry.id));
        }
        entry
    }

    fn create_draft_session_in(&self, workspace: WorkspaceModel, kind: ProviderKind) -> SessionEntry {
        let cwd = PathBuf::from(workspace.path.get_untracked().as_ref());
        let default_model = self
            .default_models_signal()
            .with_untracked(|models| models.get(&kind).cloned());
        let entry = self.create_session_entry(
            &cwd,
            None,
            true,
            kind,
            None,
            TitleSource::Default,
            TitleStage::Seed,
            now_unix_millis(),
            default_model,
            None,
            None,
            None,
            None,
            false,
            false,
            true,
        );
        workspace.sessions.update(|list| list.push(entry));
        self.prefetch_session_catalog(entry.id);
        entry
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn create_session_entry(
        &self,
        cwd: &Path,
        session_id: Option<String>,
        history_loaded: bool,
        kind: ProviderKind,
        saved_title: Option<String>,
        title_source: TitleSource,
        title_stage: TitleStage,
        updated_at: u64,
        saved_model: Option<ModelInfo>,
        saved_effort: Option<String>,
        saved_permission_mode: Option<String>,
        saved_context_tokens: Option<u64>,
        saved_context_window: Option<u64>,
        pinned: bool,
        archived: bool,
        draft: bool,
    ) -> SessionEntry {
        let (id, generation) = self.inner.with(|i| {
            let id = i.next_session_id;
            i.next_session_id += 1;
            let generation = i.next_generation;
            i.next_generation += 1;
            (id, generation)
        });
        let default_title = match &session_id {
            Some(stored_id) => session_title(stored_id),
            None => tr("New Session", "新建会话").to_owned(),
        };
        let saved_title = saved_title
            .map(|title| title.trim().to_owned())
            .filter(|title| !title.is_empty());
        let (title, title_source, title_stage) = match saved_title {
            Some(title) if title_source != TitleSource::Default => (title, title_source, title_stage),
            _ => (default_title, TitleSource::Default, TitleStage::Seed),
        };
        let started = session_id.is_some();
        let mut effort_state = provider::provider(kind).default_effort_state();
        let selected_effort = saved_effort.or_else(|| {
            (session_id.is_none())
                .then(|| self.agent_default_effort(kind))
                .flatten()
        });
        if let Some(effort) = selected_effort.filter(|effort| !effort.is_empty()) {
            let supported = effort_state.options.is_empty()
                || effort_state
                    .options
                    .iter()
                    .any(|option| option.id == effort);
            if supported {
                effort_state.selected = Some(effort);
            }
        }
        // Observed Pi models carry no provider, and Pi's set_model needs one;
        // the resumed Pi session keeps its model, and the catalog refreshes it.
        let pending_model = saved_model.clone().filter(|model| {
            kind != ProviderKind::Pi || model.provider.is_some()
        });
        let context_window = saved_context_window
            .filter(|window| *window > 0)
            .or_else(|| {
                saved_model
                    .as_ref()
                    .and_then(|model| model.context_window)
            });
        let awaiting_default_model = session_id.is_none() && saved_model.is_none();
        let provider_modes = provider::provider(kind).permission_modes();
        let supported_modes = provider_modes;
        let permission_mode = saved_permission_mode
            .as_deref()
            .and_then(PermissionMode::from_name)
            .filter(|mode| supported_modes.contains(mode))
            .unwrap_or_else(|| {
                let default = provider::provider(kind).default_permission_mode();
                if supported_modes.contains(&default) {
                    default
                } else {
                    PermissionMode::Ask
                }
            });
        let model = self.owner.run(|| SessionModel {
            id,
            meta: signal(SessionMeta {
                title,
                title_source,
                title_stage,
                status: SessionStatus::Idle,
                provider: kind,
                session_id: session_id.clone(),
                started,
                draft,
                model: saved_model,
                permission_mode,
                cost_usd: None,
                context_tokens: saved_context_tokens,
                context_window,
                context_ratio: None,
                updated_at: if updated_at == 0 {
                    now_unix_millis()
                } else {
                    updated_at
                },
                pinned,
                archived,
                automation_id: None,
                bot_id: None,
                bot_home: false,
            }),
            items: signal(Vec::new()),
            permission: signal(None),
            attention: signal(false),
            models: signal(Vec::new()),
            models_loaded: signal(false),
            permission_modes: signal(provider_modes.to_vec()),
            draft: signal(ComposerDraft::default()),
            slash_commands: signal(Vec::new()),
            stats: signal(SessionStats::default()),
            effort: signal(effort_state),
            title_pending: signal(false),
            active_output: signal(false),
            queued: signal(Vec::new()),
        });
        let mut reducer = Reducer::new();
        if let Some(stored_id) = &session_id {
            reducer.set_session_id(stored_id.clone());
        }
        self.inner.with(|i| {
            i.runtime.insert(
                id,
                SessionRuntime {
                    model,
                    cwd: cwd.to_path_buf(),
                    provider: provider::provider(kind),
                    process: None,
                    reducer,
                    allowed_tools: HashSet::new(),
                    generation,
                    history_loaded,
                    history_loading: false,
                    pending_model,
                    pending_texts: Vec::new(),
                    mobile_uploads: Vec::new(),
                    current_turn_id: None,
                    session_ready: false,
                    catalog_source: CatalogSource::None,
                    awaiting_default_model,
                    turn_metrics: TurnMetrics::default(),
                    turn_started_at: None,
                    spawned_effort: None,
                    spawned_permission_mode: None,
                    permission_config_id: None,
                    agent_permission_modes: Vec::new(),
                    permission_capability_known: false,
                    reported_permission_mode: None,
                    pending_permission_request: None,
                    pending_permission_report: None,
                    permission_retry_on_idle: false,
                    title_request: 0,
                },
            );
        });
        self.seed_session_from_catalog(model, kind);
        SessionEntry { id, model }
    }

    /// Remove one session entry and its runtime from a workspace.
    pub(super) fn remove_session_entry(&self, workspace: WorkspaceModel, id: SessionId) {
        self.finish_automation_run_for_session(
            id,
            AutomationRunStatus::Failed,
            Some(tr("The session was deleted.", "会话已删除。")),
        );
        workspace
            .sessions
            .update(|list| list.retain(|entry| entry.id != id));
        self.inner.with(|i| {
            i.runtime.remove(&id);
        });
    }

    /// Drop empty draft sessions from a workspace, keeping `keep` when given.
    pub(super) fn discard_empty_drafts_except(
        &self,
        workspace: WorkspaceModel,
        keep: Option<SessionId>,
    ) {
        let stale: Vec<SessionId> = workspace.sessions.with_untracked(|list| {
            list.iter()
                .filter(|entry| {
                    Some(entry.id) != keep
                        && entry.model.meta.get_untracked().draft
                        && entry.model.draft.get_untracked().is_empty()
                })
                .map(|entry| entry.id)
                .collect()
        });
        if stale.is_empty() {
            return;
        }
        workspace
            .sessions
            .update(|list| list.retain(|entry| !stale.contains(&entry.id)));
        self.inner.with(|i| {
            for id in stale {
                i.runtime.remove(&id);
            }
        });
    }

    /// Discard the active draft of a workspace being left when its composer is empty.
    pub(super) fn discard_empty_active_draft(&self, workspace: WorkspaceModel) {
        let Some(active) = workspace.active.get_untracked() else {
            return;
        };
        let should_discard = workspace.sessions.with_untracked(|list| {
            list.iter()
                .find(|entry| entry.id == active)
                .is_some_and(|entry| {
                    entry.model.meta.get_untracked().draft
                        && entry.model.draft.get_untracked().is_empty()
                })
        });
        if !should_discard {
            return;
        }
        self.remove_session_entry(workspace, active);
        let next = workspace.sessions.with_untracked(|list| {
            list.iter()
                .find(|entry| !entry.model.meta.get_untracked().archived)
                .map(|entry| entry.id)
        });
        workspace.active.set(next);
    }

    /// Discard the current workspace's empty active draft when switching away to `next_index`.
    pub(super) fn discard_leaving_workspace_draft(&self, next_index: Option<usize>) {
        let current = self.active_workspace_index();
        if current == next_index {
            return;
        }
        let Some(workspace) = current.and_then(|index| {
            self.workspaces_signal()
                .with_untracked(|list| list.get(index).copied())
        }) else {
            return;
        };
        self.discard_empty_active_draft(workspace);
    }

    /// Refresh a draft session's sidebar preview title from its composer content.
    pub fn sync_draft_title(&self, session_id: SessionId) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let eligible = model.meta.with_untracked(|meta| {
            meta.draft && meta.title_source == TitleSource::Default
        });
        if !eligible {
            return;
        }
        let preview = model
            .draft
            .with_untracked(draft_preview_title);
        let changed = model.meta.with_untracked(|meta| meta.title != preview);
        if changed {
            model.meta.update(|meta| meta.title = preview);
        }
    }

    /// Select a session: clear its attention flag and load history if needed.
    pub fn select_session(&self, session: Option<SessionId>) {
        self.select_session_with_save(session, true);
    }

    pub(super) fn select_session_with_save(&self, session: Option<SessionId>, save: bool) {
        let Some(workspace) = self.active_workspace() else {
            return;
        };
        if let Some(id) = session {
            // The session must belong to the current workspace.
            if !workspace
                .sessions
                .with_untracked(|list| list.iter().any(|e| e.id == id))
            {
                return;
            }
            self.discard_empty_drafts_except(workspace, Some(id));
            workspace.active.set(Some(id));
        }
        if let Some(entry) = workspace.sessions.with_untracked(|list| {
            list.iter()
                .find(|entry| Some(entry.id) == workspace.active.get_untracked())
                .copied()
        }) {
            self.clear_attention(entry.model);
        }
        if let Some(id) = workspace.active.get_untracked() {
            self.prefetch_session_catalog(id);
            self.ensure_history_loaded(id);
        }
        if save {
            self.save_state();
        }
    }

    pub(super) fn clear_attention(&self, model: SessionModel) {
        if model.attention.get_untracked() {
            model.attention.set(false);
        }
    }

    /// Load the session transcript into the timeline (only once), reading and
    /// parsing the transcript off the UI thread so startup and session
    /// switches stay responsive.
    pub(super) fn ensure_history_loaded(&self, id: SessionId) {
        let Some((cwd, stored_id, needs_load, prov)) = self.inner.with(|i| {
            let rt = i.runtime.get_mut(&id)?;
            let stored_id = rt
                .reducer
                .session_id()
                .map(str::to_owned)
                .or_else(|| rt.model.meta.get_untracked().session_id.clone());
            let needs_load = !rt.history_loaded && !rt.history_loading;
            if needs_load && stored_id.is_some() {
                rt.history_loading = true;
            }
            Some((rt.cwd.clone(), stored_id, needs_load, rt.provider))
        }) else {
            return;
        };
        if !needs_load {
            return;
        }
        let Some(stored_id) = stored_id else {
            self.inner.with(|i| {
                if let Some(rt) = i.runtime.get_mut(&id) {
                    rt.history_loaded = true;
                }
            });
            return;
        };
        let store = *self;
        spawn(async move {
            let cwd_for_load = cwd;
            let id_for_load = stored_id.clone();
            let handle = background(async move {
                prov.load_history(&cwd_for_load, &id_for_load)
            });
            let loaded = handle.await.ok().flatten();
            store.apply_loaded_history(id, stored_id, loaded);
        });
    }

    /// Apply a transcript loaded on a background thread.
    fn apply_loaded_history(
        &self,
        id: SessionId,
        stored_id: String,
        loaded: Option<LoadedHistory>,
    ) {
        let exists = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&id) else {
                return false;
            };
            rt.history_loading = false;
            rt.history_loaded = true;
            true
        });
        if !exists {
            return;
        }
        let Some(LoadedHistory {
            reducer: replayed,
            items,
            usage,
        }) = loaded
        else {
            return;
        };
        let Some(model) = self.session_model(id) else {
            return;
        };
        let items: Vec<Item> = if model.meta.get_untracked().bot_id.is_some() {
            items
                .into_iter()
                .map(|item| match item {
                    Item::User {
                        id,
                        text,
                        attachments,
                        created_at_ms,
                    } => Item::User {
                        id,
                        text: strip_bot_preamble(&text),
                        attachments,
                        created_at_ms,
                    },
                    other => other,
                })
                .collect()
        } else {
            items
        };
        let slots: Vec<ItemSlot> = self.owner.run(|| {
            items
                .into_iter()
                .map(|item| {
                    let id = item.id();
                    let key = self.next_item_key();
                    let open = matches!(
                        &item,
                        Item::Tool { tool, .. }
                            if !tool.images.is_empty() && tool.status != ToolStatus::Failed
                    );
                    let created_at_ms = item.created_at_ms();
                    ItemSlot {
                        key,
                        id,
                        data: signal(ItemData::from_item(item)),
                        open: signal(open),
                        fold: signal(None),
                        started_at: None,
                        finished_at: signal(None),
                        created_at_ms,
                    }
                })
                .collect()
        });
        let history_title = items_title(&slots);
        let default_title = session_title(&stored_id);
        let meta = model.meta.get_untracked();
        let has_items = model.items.with_untracked(|list| !list.is_empty());
        if !has_items && meta.status == SessionStatus::Idle {
            self.inner.with(|i| {
                if let Some(rt) = i.runtime.get_mut(&id) {
                    rt.reducer = replayed;
                    rt.reducer.set_session_id(stored_id.clone());
                }
            });
            model.items.set(slots);
            if meta.title_source == TitleSource::Default
                && (meta.title == default_title || meta.title.is_empty())
                && let Some(history_title) = history_title.clone() {
                    model.meta.update(|m| {
                        m.title = history_title;
                        m.title_source = TitleSource::Auto;
                        m.title_stage = TitleStage::Seed;
                    });
                }
        } else {
            // A live message arrived while the transcript was loading: keep
            // the live reducer state and put history before it.
            model.items.update(|list| {
                let mut combined = slots;
                combined.extend(list.iter().copied());
                *list = combined;
            });
            self.inner.with(|i| {
                if let Some(rt) = i.runtime.get_mut(&id) {
                    rt.reducer.set_session_id(stored_id.clone());
                }
            });
            if meta.title_source == TitleSource::Default
                && (meta.title == default_title
                    || meta.title.is_empty()
                    || meta.title == "New Session"
                    || meta.title == "新建会话")
                && let Some(history_title) = history_title {
                    model.meta.update(|m| {
                        m.title = history_title;
                        m.title_source = TitleSource::Auto;
                        m.title_stage = TitleStage::Seed;
                    });
                }
        }
        let resolved_window = self.resolve_context_window(model, usage.context_window);
        let mut context_changed = false;
        model.meta.update(|m| {
            let tokens = if has_items {
                m.context_tokens.or(usage.context_tokens)
            } else {
                usage.context_tokens.or(m.context_tokens)
            };
            let window = if has_items {
                m.context_window.or(resolved_window)
            } else {
                resolved_window.or(m.context_window)
            };
            let ratio = if has_items {
                m.context_ratio.or(usage.context_ratio)
            } else {
                usage.context_ratio.or(m.context_ratio)
            };
            if m.context_tokens != tokens {
                m.context_tokens = tokens;
                context_changed = true;
            }
            if m.context_window != window {
                m.context_window = window;
                context_changed = true;
            }
            if m.context_ratio != ratio {
                m.context_ratio = ratio;
                context_changed = true;
            }
        });
        if context_changed {
            self.save_state();
        }
    }

    /// Re-read context usage from the provider transcript after a turn that
    /// reported no token usage (Qoder free models, Codex rollouts).
    pub(super) fn refresh_history_usage(&self, id: SessionId) {
        let Some((cwd, stored_id, prov)) = self.inner.with(|i| {
            let rt = i.runtime.get(&id)?;
            let stored_id = rt
                .reducer
                .session_id()
                .map(str::to_owned)
                .or_else(|| rt.model.meta.get_untracked().session_id)?;
            Some((rt.cwd.clone(), stored_id, rt.provider))
        }) else {
            return;
        };
        let store = *self;
        spawn(async move {
            let handle = background(async move { prov.session_usage(&cwd, &stored_id) });
            if let Ok(Some(usage)) = handle.await {
                store.apply_history_usage(id, usage);
            }
        });
    }

    fn apply_history_usage(&self, id: SessionId, usage: crate::agent::provider::HistoryUsage) {
        let Some(model) = self.session_model(id) else {
            return;
        };
        if model.meta.get_untracked().status != SessionStatus::Idle {
            return;
        }
        let resolved_window = self.resolve_context_window(model, usage.context_window);
        let mut changed = false;
        model.meta.update(|m| {
            let tokens = usage.context_tokens.or(m.context_tokens);
            let window = resolved_window.or(m.context_window);
            let ratio = if usage.context_tokens.is_some() {
                None
            } else {
                usage.context_ratio.or(m.context_ratio)
            };
            if m.context_tokens != tokens {
                m.context_tokens = tokens;
                changed = true;
            }
            if m.context_window != window {
                m.context_window = window;
                changed = true;
            }
            if m.context_ratio != ratio {
                m.context_ratio = ratio;
                changed = true;
            }
        });
        if changed {
            self.save_state();
        }
    }

    /// Sidebar workspace header click: make that workspace current.
    pub fn open_workspace_at(&self, index: usize) {
        self.close_automations();
        self.activate_workspace(index, true);
    }

    /// Click a session in a workspace: switch to that workspace and select the session.
    pub fn select_in_workspace(&self, workspace: WorkspaceModel, session_id: SessionId) {
        self.close_automations();
        if !workspace
            .sessions
            .with_untracked(|list| list.iter().any(|entry| entry.id == session_id))
        {
            return;
        }
        let index = self
            .workspaces_signal()
            .with_untracked(|list| list.iter().position(|w| w.id == workspace.id));
        if let Some(index) = index {
            self.discard_leaving_workspace_draft(Some(index));
            self.active_workspace_signal().set(Some(index));
        }
        self.refresh_git_checkout(workspace);
        self.discard_empty_drafts_except(workspace, Some(session_id));
        workspace.active.set(Some(session_id));
        if let Some(entry) = workspace
            .sessions
            .with_untracked(|list| list.iter().find(|entry| entry.id == session_id).copied())
        {
            self.clear_attention(entry.model);
        }
        self.ensure_history_loaded(session_id);
        self.save_state();
    }

    pub fn set_session_pinned(&self, workspace: WorkspaceModel, id: SessionId, pinned: bool) {
        let Some(entry) = workspace
            .sessions
            .with_untracked(|list| list.iter().copied().find(|entry| entry.id == id))
        else {
            return;
        };
        if entry.model.meta.with_untracked(|meta| meta.pinned) == pinned {
            return;
        }
        entry.model.meta.update(|meta| meta.pinned = pinned);
        self.save_state();
    }

    pub fn set_session_archived(&self, workspace: WorkspaceModel, id: SessionId, archived: bool) {
        let Some(entry) = workspace
            .sessions
            .with_untracked(|list| list.iter().copied().find(|entry| entry.id == id))
        else {
            return;
        };
        if archived && entry.model.meta.with_untracked(|meta| meta.draft) {
            // Drafts never persist; archiving one simply discards the row.
            self.delete_session_in(workspace, id);
            return;
        }
        if entry.model.meta.with_untracked(|meta| meta.archived) == archived {
            return;
        }
        entry.model.meta.update(|meta| meta.archived = archived);
        if archived && workspace.active.get_untracked() == Some(id) {
            let next = workspace.sessions.with_untracked(|list| {
                list.iter()
                    .find(|candidate| {
                        candidate.id != id
                            && !candidate.model.meta.get_untracked().archived
                    })
                    .map(|candidate| candidate.id)
            });
            if let Some(next) = next {
                workspace.active.set(Some(next));
                self.ensure_history_loaded(next);
            } else if workspace.bot_owner.is_none() {
                let kind = self.default_new_provider();
                let next = self.new_session_in(workspace, kind);
                workspace.active.set(Some(next.id));
            } else {
                workspace.active.set(None);
            }
        }
        self.save_state();
    }

    /// Delete one session in a workspace.
    pub fn delete_session_in(&self, workspace: WorkspaceModel, id: SessionId) {
        self.remove_session_entry(workspace, id);
        if workspace.active.get_untracked() == Some(id) {
            let next = workspace
                .sessions
                .with_untracked(|l| l.first().map(|e| e.id));
            workspace.active.set(next);
            if next.is_none() {
                if workspace.bot_owner.is_none() {
                    let kind = self.default_new_provider();
                    let entry = self.new_session_in(workspace, kind);
                    workspace.active.set(Some(entry.id));
                }
            } else if let Some(next) = next {
                self.ensure_history_loaded(next);
            }
        }
        self.save_state();
    }

    /// Delete one session in the current workspace.
    pub fn delete_session(&self, id: SessionId) {
        let Some(workspace) = self.active_workspace() else {
            return;
        };
        self.delete_session_in(workspace, id);
    }

    /// Ask for confirmation with the system alert, then delete the active session.
    pub fn confirm_delete_active_session(&self) {
        let Some(workspace) = self.active_workspace() else {
            return;
        };
        let Some(session) = self.active_session() else {
            return;
        };
        let session_id = session.id;
        let title = session
            .meta
            .with_untracked(|meta| meta.title.clone());
        let store = *self;
        spawn(async move {
            let answer = nsh_core::element::dialog(AlertDialogRequest {
                id: 0,
                title: Some(tr("Delete session?", "删除会话？")),
                message: Some(if crate::i18n::chinese() {
                    format!("“{title}”将被永久删除，此操作无法撤销。")
                } else {
                    format!("“{title}” will be permanently deleted. This cannot be undone.")
                }),
                buttons: vec![
                    DialogButton {
                        text: tr("Cancel", "取消"),
                        style: DialogButtonStyle::Cancel,
                    },
                    DialogButton {
                        text: tr("Delete", "删除"),
                        style: DialogButtonStyle::Destructive,
                    },
                ],
                cancelable: true,
                sheet: false,
                input: None,
            })
            .await;
            if answer.index == 1 {
                store.delete_session_in(workspace, session_id);
            }
        });
    }

    /// Working directory the session's agent runs in.
    pub fn session_cwd(&self, session_id: SessionId) -> Option<PathBuf> {
        self.inner
            .with(|i| i.runtime.get(&session_id).map(|rt| rt.cwd.clone()))
    }
}

/// Sidebar preview title for an unsent draft session, derived from the composer.
fn draft_preview_title(draft: &ComposerDraft) -> String {
    let text = draft.text.trim();
    let title = if !text.is_empty() {
        seed_title(text, TITLE_MAX_CHARS).or_else(|| {
            text.lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .map(|line| truncate_chars(line, TITLE_MAX_CHARS))
        })
    } else {
        draft.attachments.first().and_then(|attachment| {
            seed_title(&attachment.name, TITLE_MAX_CHARS)
                .or_else(|| Some(truncate_chars(&attachment.name, TITLE_MAX_CHARS)))
        })
    };
    title.unwrap_or_else(|| tr("New Session", "新建会话").to_owned())
}
