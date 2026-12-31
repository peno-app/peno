//! Session lifecycle: creating, selecting, loading history and deleting sessions.

use super::helpers::now_unix_millis;
use super::settings::NewSessionSelection;
use super::titles::{items_title, session_title};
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
        let selection = self.new_session_selection(Some(workspace));
        let entry = self.new_session_in(workspace, selection);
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
        let selection = self.new_session_selection(Some(workspace));
        let entry = self.new_session_in(workspace, selection);
        workspace.active.set(Some(entry.id));
        self.save_state();
    }

    pub(super) fn new_session_in(
        &self,
        workspace: WorkspaceModel,
        selection: NewSessionSelection,
    ) -> SessionEntry {
        // One draft per workspace: reuse a draft that already has composer
        // content, refresh an untouched empty draft to current defaults.
        let existing = workspace.sessions.with_untracked(|list| {
            list.iter().copied().find(|entry| {
                entry
                    .model
                    .meta
                    .with_untracked(|meta| meta.draft && !meta.archived)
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
        let entry = self.create_draft_session_in(workspace, selection);
        if active_was_draft {
            workspace.active.set(Some(entry.id));
        }
        entry
    }

    fn create_draft_session_in(
        &self,
        workspace: WorkspaceModel,
        selection: NewSessionSelection,
    ) -> SessionEntry {
        let cwd = PathBuf::from(workspace.path.get_untracked().as_ref());
        let kind = selection.kind;
        let entry = self.create_session_entry(
            &cwd,
            None,
            true,
            kind,
            None,
            TitleSource::Default,
            TitleStage::Seed,
            now_unix_millis(),
            selection.model,
            selection.effort,
            selection
                .permission_mode
                .map(|mode| mode.as_str().to_owned()),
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
            Some(title) if title_source != TitleSource::Default => {
                (title, title_source, title_stage)
            }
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
        let pending_model = saved_model
            .clone()
            .filter(|model| kind != ProviderKind::Pi || model.provider.is_some());
        let context_window = saved_context_window
            .filter(|window| *window > 0)
            .or_else(|| saved_model.as_ref().and_then(|model| model.context_window));
        let awaiting_default_model = session_id.is_none() && saved_model.is_none();
        let provider_modes = provider::provider(kind).permission_modes();
        let supported_modes = provider_modes;
        let permission_mode = saved_permission_mode
            .as_deref()
            .and_then(PermissionMode::from_name)
            .filter(|mode| supported_modes.contains(mode))
            .unwrap_or_else(|| self.default_permission_mode_for(kind));
        let model = self.owner.run(|| SessionModel {
            id,
            meta: signal(SessionMeta {
                title,
                title_source,
                title_stage,
                status: SessionStatus::Idle,
                model_log: Default::default(),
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
                last_message_preview: None,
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
            effort_by_model: signal(HashMap::new()),
            title_pending: signal(false),
            active_output: signal(false),
            queue: signal(Vec::new()),
            queue_paused: signal(false),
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
                    history_preview: mobile::HistoryPreview::Unread,
                    pending_model,
                    model_switches: Default::default(),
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
                    pending_question: None,
                    title_request: 0,
                    pending_steer: None,
                    steer_disabled: false,
                    steer_interrupt_pending: false,
                },
            );
        });
        self.seed_session_from_catalog(model, kind);
        SessionEntry { id, model }
    }

    /// Register a session created for a background bot or automation run in its
    /// workspace without changing global workspace/session selection or
    /// discarding drafts.
    pub(super) fn register_background_session_in(
        &self,
        workspace: WorkspaceModel,
        entry: SessionEntry,
    ) {
        workspace.sessions.update(|list| list.push(entry));
    }

    /// Remove one session entry and its runtime from a workspace.
    pub(super) fn remove_session_entry(&self, workspace: WorkspaceModel, id: SessionId) {
        self.finish_automation_run_for_session(
            id,
            AutomationRunStatus::Failed,
            Some(tr("The session was deleted.", "会话已删除。")),
        );
        let removed = workspace.sessions.with_untracked(|list| {
            list.iter()
                .filter(|entry| entry.id == id)
                .map(|entry| entry.model)
                .collect::<Vec<_>>()
        });
        workspace
            .sessions
            .update(|list| list.retain(|entry| entry.id != id));
        self.inner.with(|i| {
            i.runtime.remove(&id);
        });
        for model in removed {
            model.dispose();
        }
    }

    /// Drop empty draft sessions from a workspace, keeping `keep` when given.
    pub(super) fn discard_empty_drafts_except(
        &self,
        workspace: WorkspaceModel,
        keep: Option<SessionId>,
    ) {
        let stale: Vec<(SessionId, SessionModel)> = workspace.sessions.with_untracked(|list| {
            list.iter()
                .filter(|entry| {
                    Some(entry.id) != keep
                        && entry.model.meta.get_untracked().draft
                        && entry.model.draft.get_untracked().is_empty()
                })
                .map(|entry| (entry.id, entry.model))
                .collect()
        });
        if stale.is_empty() {
            return;
        }
        let stale_ids: Vec<SessionId> = stale.iter().map(|(id, _)| *id).collect();
        workspace
            .sessions
            .update(|list| list.retain(|entry| !stale_ids.contains(&entry.id)));
        self.inner.with(|i| {
            for id in &stale_ids {
                i.runtime.remove(id);
            }
        });
        for (_, model) in stale {
            model.dispose();
        }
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
        let eligible = model
            .meta
            .with_untracked(|meta| meta.draft && meta.title_source == TitleSource::Default);
        if !eligible {
            return;
        }
        let preview = model.draft.with_untracked(draft_preview_title);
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
    pub fn ensure_history_loaded(&self, id: SessionId) {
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
            crate::compat::mark_dirty();
            return;
        };
        crate::compat::mark_dirty();
        let store = *self;
        let id_for_load = stored_id.clone();
        spawn(async move {
            let loaded = blocking(move || prov.load_history(&cwd, &id_for_load))
                .await
                .ok()
                .flatten();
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
        crate::compat::mark_dirty();
        let Some(LoadedHistory {
            reducer: mut replayed,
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
        let mut items = items;
        // Dividers already shown live must not be replayed a second time.
        let live = model.items.with_untracked(|list| {
            list.iter()
                .filter(|slot| {
                    slot.data
                        .with_untracked(|data| matches!(data, ItemData::ModelSwitch { .. }))
                })
                .count()
        });
        let dividers = model.meta.get_untracked().model_log.dividers;
        let saved = dividers.len().saturating_sub(live);
        super::model_log::restore_dividers(&mut items, &mut replayed, &dividers[..saved]);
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
                && let Some(history_title) = history_title.clone()
            {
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
                && let Some(history_title) = history_title
            {
                model.meta.update(|m| {
                    m.title = history_title;
                    m.title_source = TitleSource::Auto;
                    m.title_stage = TitleStage::Seed;
                });
            }
        }
        let preview = model.items.with_untracked(|items| {
            items
                .iter()
                .rev()
                .find_map(|slot| slot.data.with_untracked(crate::state::item_preview))
        });
        let mut preview_changed = false;
        if let Some(preview) = preview
            && model.meta.with_untracked(|meta| {
                meta.last_message_preview.as_deref() != Some(preview.as_str())
            })
        {
            model
                .meta
                .update(|meta| meta.last_message_preview = Some(preview));
            preview_changed = true;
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
        if context_changed || preview_changed {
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
            let handle = blocking(move || prov.session_usage(&cwd, &stored_id));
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
                        candidate.id != id && !candidate.model.meta.get_untracked().archived
                    })
                    .map(|candidate| candidate.id)
            });
            if let Some(next) = next {
                workspace.active.set(Some(next));
                self.ensure_history_loaded(next);
            } else if workspace.bot_owner.is_none() {
                let selection = self.new_session_selection(Some(workspace));
                let next = self.new_session_in(workspace, selection);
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
                    let selection = self.new_session_selection(Some(workspace));
                    let entry = self.new_session_in(workspace, selection);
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
        self.delete_session_in(workspace, session_id);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::events::{AgentEvent, PermissionMode};
    use crate::agent::provider::{HistoryUsage, SessionAdapter};
    use serde_json::Value;
    use std::time::Duration;

    struct NullAdapter;

    impl SessionAdapter for NullAdapter {
        fn parse_line(&mut self, _line: &str) -> Vec<AgentEvent> {
            Vec::new()
        }
    }

    struct SlowHistoryProvider;

    impl Provider for SlowHistoryProvider {
        fn kind(&self) -> ProviderKind {
            ProviderKind::Claude
        }
        fn program(&self) -> String {
            "slow-stub".to_owned()
        }
        fn launch_args(
            &self,
            _resume: Option<&str>,
            _effort: Option<&str>,
            _permission_mode: PermissionMode,
        ) -> Vec<String> {
            Vec::new()
        }
        fn permission_modes(&self) -> &'static [PermissionMode] {
            &[]
        }
        fn adapter(&self, _resume: Option<&str>) -> Box<dyn SessionAdapter> {
            Box::new(NullAdapter)
        }
        fn user_message_line(
            &self,
            _text: &str,
            _session_id: Option<&str>,
            _model: Option<&ModelInfo>,
            _effort: Option<&str>,
        ) -> Option<String> {
            None
        }
        fn allow_line(
            &self,
            _request_id: &str,
            _raw_id: Option<&Value>,
            _input: &Value,
        ) -> Option<String> {
            None
        }
        fn deny_line(
            &self,
            _request_id: &str,
            _raw_id: Option<&Value>,
            _message: &str,
        ) -> Option<String> {
            None
        }
        fn interrupt_line(
            &self,
            _session_id: Option<&str>,
            _turn_id: Option<&str>,
        ) -> Option<String> {
            None
        }
        fn models_request_line(&self) -> String {
            String::new()
        }
        fn set_model_line(&self, _session_id: Option<&str>, _model: &ModelInfo) -> Option<String> {
            None
        }
        fn list_sessions(&self, _cwd: &Path) -> Vec<String> {
            Vec::new()
        }
        fn load_history(&self, _cwd: &Path, _session_id: &str) -> Option<LoadedHistory> {
            std::thread::sleep(Duration::from_millis(300));
            None
        }
        fn session_usage(&self, _cwd: &Path, _session_id: &str) -> Option<HistoryUsage> {
            std::thread::sleep(Duration::from_millis(250));
            None
        }
    }

    static SLOW_PROVIDER: SlowHistoryProvider = SlowHistoryProvider;

    #[tokio::test(flavor = "current_thread")]
    async fn blocking_load_history_and_usage_do_not_stall_engine_thread() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let dir = tempfile::tempdir().unwrap();
                crate::compat::set_data_dir(None);
                let store = Store::new();
                let entry = store.create_session_entry(
                    dir.path(),
                    Some("stored-slow-1".to_owned()),
                    false,
                    ProviderKind::Claude,
                    None,
                    TitleSource::Default,
                    TitleStage::Seed,
                    now_unix_millis(),
                    None,
                    None,
                    None,
                    None,
                    None,
                    false,
                    false,
                    false,
                );
                store.inner.with(|i| {
                    if let Some(rt) = i.runtime.get_mut(&entry.id) {
                        rt.provider = &SLOW_PROVIDER;
                    }
                });

                let start = std::time::Instant::now();
                store.ensure_history_loaded(entry.id);
                tokio::time::sleep(Duration::from_millis(40)).await;
                let elapsed = start.elapsed();
                assert!(
                    elapsed < Duration::from_millis(200),
                    "history load stalled single-thread engine for {elapsed:?}"
                );

                let deadline = std::time::Instant::now() + Duration::from_secs(3);
                while store.history_loading(entry.id) && std::time::Instant::now() < deadline {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                assert!(!store.history_loading(entry.id), "history load finished");

                // session_usage also runs synchronously and must stay off the runtime.
                store.inner.with(|i| {
                    if let Some(rt) = i.runtime.get_mut(&entry.id) {
                        rt.history_loaded = true;
                    }
                });
                let usage_start = std::time::Instant::now();
                store.refresh_history_usage(entry.id);
                tokio::time::sleep(Duration::from_millis(30)).await;
                assert!(
                    usage_start.elapsed() < Duration::from_millis(200),
                    "session_usage stalled single-thread engine for {:?}",
                    usage_start.elapsed()
                );
            })
            .await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn bot_and_automation_runs_keep_selection_and_drafts_unchanged() {
        tokio::task::LocalSet::new()
            .run_until(async {
                crate::compat::set_data_dir(None);
                let store = Store::new();
                // Never treat installed real CLIs as selectable; use the fixture script.
                let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../tests/fixtures/fake-claude.py")
                    .to_string_lossy()
                    .into_owned();
                store.agent_launch_signal().update(|map| {
                    map.insert(
                        ProviderKind::Claude,
                        crate::agent::provider::LaunchConfig {
                            command: fixture,
                            arguments: String::new(),
                            env: String::new(),
                            effort: String::new(),
                        },
                    );
                });

                let dir_a = tempfile::tempdir().unwrap();
                let dir_b = tempfile::tempdir().unwrap();
                store.push_workspace(
                    dir_a.path().to_path_buf(),
                    Vec::new(),
                    false,
                    WorkspaceIcon::None,
                    None,
                    false,
                    None,
                    None,
                );
                store.push_workspace(
                    dir_b.path().to_path_buf(),
                    Vec::new(),
                    false,
                    WorkspaceIcon::None,
                    None,
                    false,
                    None,
                    None,
                );
                let ws_a = store.workspaces_signal().get_untracked()[0];
                let ws_b = store.workspaces_signal().get_untracked()[1];
                store.active_workspace_signal().set(Some(0));

                let make_started = |ws_path: &Path, title: &str| {
                    store.create_session_entry(
                        ws_path,
                        Some(format!("sess-{title}")),
                        true,
                        ProviderKind::Claude,
                        Some(title.to_owned()),
                        TitleSource::User,
                        TitleStage::Refined,
                        now_unix_millis(),
                        None,
                        None,
                        None,
                        None,
                        None,
                        false,
                        false,
                        false,
                    )
                };
                let selected_a = make_started(dir_a.path(), "a-selected");
                ws_a.sessions.update(|list| list.push(selected_a));
                ws_a.active.set(Some(selected_a.id));
                let draft_a = store.new_session_in(
                    ws_a,
                    store.new_session_selection_for_agent(Some(ws_a), ProviderKind::Claude),
                );
                let selected_b = make_started(dir_b.path(), "b-selected");
                ws_b.sessions.update(|list| list.push(selected_b));
                ws_b.active.set(Some(selected_b.id));

                // Background session registration helper never touches selection.
                let bg_entry = make_started(dir_b.path(), "b-background");
                store.register_background_session_in(ws_b, bg_entry);
                assert_eq!(store.active_workspace_index(), Some(0));
                assert_eq!(ws_a.active.get_untracked(), Some(selected_a.id));
                assert_eq!(ws_b.active.get_untracked(), Some(selected_b.id));

                // Creating a bot home session and running an automation must leave
                // global selection and existing drafts untouched.
                let bot_id = store
                    .save_bot(
                        None,
                        &crate::state::BotInput {
                            name: "Scout".into(),
                            summary: "Tests bots".into(),
                            avatar: String::new(),
                            workspace_path: dir_b.path().to_string_lossy().into_owned(),
                            provider: "claude".into(),
                            model: None,
                            effort: None,
                            permission_mode: "ask".into(),
                            enabled: true,
                            soul: String::new(),
                            memory: String::new(),
                        },
                    )
                    .expect("bot created");
                let bot_session = store.ensure_bot_home_session(bot_id).expect("bot home");
                assert!(bot_session > 0);

                let automation_id = store
                    .create_automation(crate::state::AutomationInput {
                        name: "Nightly".into(),
                        prompt: "Say hi".into(),
                        workspace_path: dir_b.path().to_string_lossy().into_owned(),
                        provider: "claude".into(),
                        model: None,
                        effort: None,
                        permission_mode: "ask".into(),
                        cron: "0 9 * * *".into(),
                        enabled: false,
                    })
                    .expect("automation created");
                let _run_id = store
                    .run_automation_now(automation_id)
                    .expect("run started");

                assert_eq!(store.active_workspace_index(), Some(0));
                assert_eq!(ws_a.active.get_untracked(), Some(selected_a.id));
                assert_eq!(ws_b.active.get_untracked(), Some(selected_b.id));
                let remaining_ids: Vec<u64> = ws_a
                    .sessions
                    .with_untracked(|list| list.iter().map(|e| e.id).collect());
                assert!(
                    remaining_ids.contains(&draft_a.id),
                    "draft session not wiped"
                );
                assert!(remaining_ids.contains(&selected_a.id));
            })
            .await;
    }
    #[tokio::test(flavor = "current_thread")]
    async fn deleting_session_releases_its_signal_cells() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let dir = tempfile::tempdir().unwrap();
                crate::compat::set_data_dir(None);
                let store = Store::new();
                assert!(store.add_workspace(dir.path().to_path_buf()));
                let workspace = store.workspaces_signal().get_untracked()[0];
                let id = workspace
                    .active
                    .get_untracked()
                    .expect("workspace draft session");
                let live_with_session = crate::compat::arena_live_cells();
                store.remove_session_entry(workspace, id);
                let live_after = crate::compat::arena_live_cells();
                assert_eq!(
                    live_with_session - live_after,
                    16,
                    "all session model signals must return to the arena"
                );
            })
            .await;
    }
}
