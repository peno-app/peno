use super::*;

impl Store {
    pub fn new_session(&self) {
        self.show_directory(false);
        self.call_or_log("new_session", json!({}));
    }

    pub fn new_session_in_workspace(&self, workspace: WorkspaceModel) {
        self.show_directory(false);
        self.call_or_log(
            "new_session_in_workspace",
            json!({ "workspace": workspace.id }),
        );
    }

    pub fn select_in_workspace(&self, workspace: WorkspaceModel, session_id: SessionId) {
        self.show_directory(workspace.bot_owner.is_some());
        self.call_or_log(
            "select_in_workspace",
            json!({ "workspace": workspace.id, "session": session_id }),
        );
    }

    pub fn focus_session(&self, session_id: SessionId) {
        let store = *self;
        self.owner.run(move || {
            drop(spawn(async move {
                if let Ok(Value::Bool(true)) = store
                    .call_method("focus_session", json!({ "session": session_id }))
                    .await
                {
                    store.show_directory(
                        store
                            .daemon_workspace()
                            .is_some_and(|ws| ws.bot_owner.is_some()),
                    );
                }
            }));
        });
    }

    pub fn delete_session_in(&self, workspace: WorkspaceModel, id: SessionId) {
        self.call_or_log(
            "delete_session_in",
            json!({ "workspace": workspace.id, "session": id }),
        );
    }

    pub fn delete_session(&self, id: SessionId) {
        if let Some(workspace) = self.active_workspace() {
            self.delete_session_in(workspace, id);
        }
    }

    pub fn delete_active_session(&self) {
        if let (Some(workspace), Some(session)) = (self.active_workspace(), self.active_session()) {
            self.delete_session_in(workspace, session.id);
        }
    }

    pub fn confirm_delete_active_session(&self) {
        let Some(workspace) = self.active_workspace() else {
            return;
        };
        if let Some(session) = self.active_session() {
            self.confirm_delete_session_in(workspace, session);
        }
    }

    pub(crate) fn confirm_delete_session_in(
        &self,
        workspace: WorkspaceModel,
        session: SessionModel,
    ) {
        let session_id = session.id;
        let title = session.meta.with_untracked(|meta| meta.title.clone());
        let store = *self;
        self.owner.run(move || {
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
            })
        });
    }

    pub fn rename_session(&self, workspace: WorkspaceModel, id: SessionId, title: String) {
        self.call_or_log(
            "rename_session",
            json!({ "workspace": workspace.id, "session": id, "title": title }),
        );
    }

    pub async fn regenerate_session_title(&self, workspace: WorkspaceModel, id: SessionId) -> bool {
        self.call_method(
            "regenerate_session_title",
            json!({ "workspace": workspace.id, "session": id }),
        )
        .await
        .ok()
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
    }

    pub fn set_session_pinned(&self, workspace: WorkspaceModel, id: SessionId, pinned: bool) {
        self.call_or_log(
            "set_session_pinned",
            json!({ "workspace": workspace.id, "session": id, "pinned": pinned }),
        );
    }

    pub fn set_session_archived(&self, workspace: WorkspaceModel, id: SessionId, archived: bool) {
        self.call_or_log(
            "set_session_archived",
            json!({ "workspace": workspace.id, "session": id, "archived": archived }),
        );
    }

    pub fn ensure_history_loaded(&self, id: SessionId) {
        self.call_or_log("ensure_history_loaded", json!({ "session": id }));
    }

    pub fn sync_draft_title(&self, session_id: SessionId) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let draft = model.draft.get_untracked();
        if model
            .meta
            .with_untracked(|meta| meta.draft && meta.title_source == TitleSource::Default)
        {
            let preview = draft_preview_title(&draft);
            if model.meta.with_untracked(|meta| meta.title != preview) {
                model.meta.update(|meta| meta.title = preview);
            }
        }
        let due = self.inner.with(|inner| {
            let mut gates = inner.draft_sync_gates.borrow_mut();
            let gate = gates.entry(session_id).or_default();
            if gate.pending || !gate.should_send(&draft) {
                return false;
            }
            gate.pending = true;
            gate.generation = gate.generation.wrapping_add(1);
            true
        });
        if due {
            // `set_draft` is O(sessions) on the daemon (it publishes a full
            // snapshot reply) and its state is only needed for crash recovery or
            // a later send. Debounce it off the keystroke path.
            self.schedule_draft_sync(session_id);
        }
    }

    /// Flush every pending debounced draft before submitting another RPC: the
    /// daemon decides whether to keep a draft session from its own draft state,
    /// so navigation and session-switch calls must see the latest text.
    pub fn flush_all_pending_drafts(&self) {
        let ids: Vec<SessionId> = self.inner.with(|inner| {
            inner
                .draft_sync_gates
                .borrow()
                .iter()
                .filter(|(_, gate)| gate.pending)
                .map(|(&id, _)| id)
                .collect()
        });
        for id in ids {
            self.flush_draft_sync(id);
        }
    }

    /// Flush a pending debounced draft synchronously before leaving the session
    /// or unmounting the composer. The daemon can drop an empty draft session on
    /// navigation, so a delayed write would be lost.
    pub fn flush_draft_sync(&self, session_id: SessionId) {
        let Some(draft) = self
            .session_model(session_id)
            .map(|model| model.draft.get_untracked())
        else {
            return;
        };
        let pending = self.inner.with(|inner| {
            let mut gates = inner.draft_sync_gates.borrow_mut();
            let gate = gates.entry(session_id).or_default();
            if !gate.pending {
                return false;
            }
            gate.pending = false;
            gate.generation = gate.generation.wrapping_add(1);
            gate.last_sent = draft.clone();
            true
        });
        if pending
            && let Err(error) = self.ipc_worker().call_sync(
                "set_draft",
                json!({ "session": session_id, "draft": draft }),
            )
        {
            eprintln!("peno-daemon call set_draft failed: {error}");
        }
    }

    fn schedule_draft_sync(&self, session_id: SessionId) {
        let store = *self;
        self.owner.run(move || {
            drop(spawn(async move {
                timer(Duration::from_millis(250)).await;
                let Some(draft) = store
                    .session_model(session_id)
                    .map(|model| model.draft.get_untracked())
                else {
                    return;
                };
                let generation = store.inner.with(|inner| {
                    let mut gates = inner.draft_sync_gates.borrow_mut();
                    let gate = gates.entry(session_id).or_default();
                    if !gate.pending {
                        return None;
                    }
                    gate.pending = false;
                    gate.last_sent = draft.clone();
                    Some(gate.generation)
                });
                let Some(generation) = generation else {
                    return;
                };
                let args = json!({ "session": session_id, "draft": draft });
                match store.ipc_worker().call("set_draft", args).await {
                    Ok(_) => {
                        let latest = store
                            .session_model(session_id)
                            .map(|model| model.draft.get_untracked());
                        let (stale, reschedule) = store.inner.with(|inner| {
                            let mut gates = inner.draft_sync_gates.borrow_mut();
                            let gate = gates.entry(session_id).or_default();
                            if gate.generation != generation {
                                return (true, false);
                            }
                            let changed = latest.is_some_and(|current| current != draft);
                            if changed {
                                gate.pending = true;
                                gate.generation = gate.generation.wrapping_add(1);
                            }
                            (false, changed)
                        });
                        if stale {
                            return;
                        }
                        store.set_daemon_error(None);
                        if reschedule {
                            store.schedule_draft_sync(session_id);
                        }
                    }
                    Err(error) => {
                        eprintln!("peno-daemon call set_draft failed: {error}");
                        store.set_daemon_error(Some(error));
                    }
                }
            }));
        });
    }

    pub(super) fn session_model(&self, id: SessionId) -> Option<SessionModel> {
        self.workspaces_signal().with_untracked(|list| {
            list.iter().find_map(|workspace| {
                workspace.sessions.with_untracked(|sessions| {
                    sessions
                        .iter()
                        .find(|entry| entry.id == id)
                        .map(|entry| entry.model)
                })
            })
        })
    }

    pub async fn send_composer(&self) -> SendOutcome {
        self.send_composer_with(None).await
    }

    pub async fn send_composer_with(&self, mode: Option<SendMode>) -> SendOutcome {
        let Some(session) = self.active_session() else {
            self.new_session();
            return SendOutcome::Handled;
        };
        self.send_draft_for_session(session, mode).await
    }

    pub(in crate::state::client) async fn send_draft_for_session(
        &self,
        session: SessionModel,
        mode: Option<SendMode>,
    ) -> SendOutcome {
        let draft = session.draft.get_untracked();
        if draft.is_empty() {
            return SendOutcome::Rejected {
                reason: "empty".into(),
            };
        }
        let pre_status = session.meta.get_untracked().status;
        let optimistic_running = pre_status == SessionStatus::Idle;
        self.inner.with(|inner| {
            inner
                .draft_sync_gates
                .borrow_mut()
                .entry(session.id)
                .or_default()
                .mark_consumed();
            inner.in_flight_sends.borrow_mut().insert(session.id);
        });
        // Optimistically clear before awaiting the RPC so a fast follow-up prompt
        // starts from an empty composer instead of appending to the sent text.
        // Daemon snapshots never write local `session.draft`, so they cannot
        // resurrect the cleared draft while the send is in flight.
        session.draft.update(ComposerDraft::clear);
        if optimistic_running {
            session
                .meta
                .update(|meta| meta.status = SessionStatus::Running);
        }

        let mut args = json!({ "draft": draft });
        if let Some(mode) = mode {
            args["mode"] = json!(mode.as_str());
        }
        // `send_composer`'s result snapshot is captured at submit time (status Running);
        // if subscription advanced during flight its newer snapshot is authoritative.
        let rpc_guard = self.next_rpc_snapshot_guard(true);
        let response = self.ipc_worker().call("send_composer", args).await;
        // Clear in-flight before applying the send's own authoritative snapshot.
        self.inner.with(|inner| {
            inner.in_flight_sends.borrow_mut().remove(&session.id);
        });
        let outcome = match response {
            Ok((result, snapshot)) => {
                self.apply_rpc_reply(snapshot, rpc_guard);
                self.set_daemon_error(None);
                result
                    .ok()
                    .and_then(|value| serde_json::from_value::<SendOutcome>(value).ok())
                    .unwrap_or(SendOutcome::Rejected {
                        reason: "not_sent".into(),
                    })
            }
            Err(error) => {
                self.set_daemon_error(Some(error));
                SendOutcome::Rejected {
                    reason: "not_sent".into(),
                }
            }
        };
        if !outcome.consumed() {
            if session.draft.with_untracked(ComposerDraft::is_empty) {
                // Restore on failure only when the user has not typed new text meanwhile.
                session.draft.set(draft);
            }
            if optimistic_running {
                session.meta.update(|meta| {
                    if meta.status == SessionStatus::Running {
                        meta.status = pre_status;
                    }
                });
            }
        }
        outcome
    }

    pub async fn withdraw_queued(&self, session_id: SessionId, id: u64) -> Option<ComposerDraft> {
        let value = self
            .call_method(
                "withdraw_queued",
                json!({ "session": session_id, "id": id }),
            )
            .await
            .ok()?;
        if value.is_null() {
            return None;
        }
        let draft: peno_daemon_api::state::types::QueuedDraft =
            serde_json::from_value(value).ok()?;
        let caret = draft.text.encode_utf16().count() as u32;
        Some(ComposerDraft {
            text: draft.text,
            caret,
            attachments: draft
                .attachments
                .into_iter()
                .map(composer::Attachment::from_daemon)
                .collect(),
            picked_skill: None,
        })
    }

    pub fn remove_queued(&self, session_id: SessionId, id: u64) {
        self.call_or_log("remove_queued", json!({ "session": session_id, "id": id }));
    }

    pub async fn promote_queued(&self, session_id: SessionId, id: u64) -> SendOutcome {
        self.call_method("promote_queued", json!({ "session": session_id, "id": id }))
            .await
            .ok()
            .and_then(|value| serde_json::from_value::<SendOutcome>(value).ok())
            .unwrap_or(SendOutcome::Rejected {
                reason: "not_sent".into(),
            })
    }

    pub fn resume_queue(&self, session_id: SessionId) {
        self.call_or_log("resume_queue", json!({ "session": session_id }));
    }

    pub fn follow_up_behavior_signal(&self) -> Signal<FollowUpBehavior> {
        self.inner.with(|inner| inner.follow_up_behavior)
    }

    pub fn set_follow_up_behavior(&self, behavior: FollowUpBehavior) {
        self.call_or_log(
            "set_follow_up_behavior",
            json!({ "behavior": behavior.as_str() }),
        );
    }

    pub async fn send_message(&self, session_id: SessionId, text: &str) -> bool {
        self.call_method(
            "send_message",
            json!({ "session": session_id, "text": text }),
        )
        .await
        .ok()
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
    }

    pub async fn queue_message(&self, session_id: SessionId, text: &str) -> bool {
        self.call_method(
            "queue_message",
            json!({ "session": session_id, "text": text }),
        )
        .await
        .ok()
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
    }

    pub fn stop_active(&self) {
        self.call_or_log("stop_active", json!({}));
    }

    pub fn stop_session(&self, session_id: SessionId) {
        self.call_or_log("stop_session", json!({ "session": session_id }));
    }

    pub fn respond_permission(&self, session_id: SessionId, decision: PermissionDecision) {
        let args = match decision {
            PermissionDecision::AllowOnce => {
                json!({ "session": session_id, "decision": "allow_once" })
            }
            PermissionDecision::AllowAlways => {
                json!({ "session": session_id, "decision": "allow_always" })
            }
            PermissionDecision::Deny => json!({ "session": session_id, "decision": "deny" }),
            PermissionDecision::Select(options) => {
                json!({ "session": session_id, "decision": "select", "options": options })
            }
        };
        self.call_or_log("respond_permission", args);
    }

    pub fn request_session_permission_mode(&self, session_id: SessionId, mode: PermissionMode) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let meta = model.meta.get_untracked();
        if !model
            .permission_modes
            .with_untracked(|modes| modes.contains(&mode))
            || meta.permission_mode == mode
        {
            return;
        }
        if mode != PermissionMode::FullAccess {
            self.set_session_permission_mode(session_id, mode);
            return;
        }
        let store = *self;
        let confirm = peno_chat_presentation::full_access_confirmation(crate::i18n::chinese());
        self.owner.run(|| {
            spawn(async move {
                let answer = nsh_core::element::dialog(AlertDialogRequest {
                    id: 0,
                    title: Some(confirm.title.to_owned()),
                    message: Some(confirm.message.to_owned()),
                    buttons: vec![
                        DialogButton {
                            text: tr("Cancel", "取消"),
                            style: DialogButtonStyle::Cancel,
                        },
                        DialogButton {
                            text: confirm.confirm.to_owned(),
                            style: DialogButtonStyle::Destructive,
                        },
                    ],
                    cancelable: true,
                    sheet: false,
                    input: None,
                })
                .await;
                if answer.index == 1 {
                    store.set_session_permission_mode(session_id, PermissionMode::FullAccess);
                }
            });
        });
    }

    pub fn set_session_permission_mode(&self, session_id: SessionId, mode: PermissionMode) {
        self.call_or_log(
            "set_session_permission_mode",
            json!({ "session": session_id, "mode": mode.as_str() }),
        );
    }

    pub fn set_session_model(&self, session_id: SessionId, chosen: ModelInfo) {
        self.call_or_log(
            "set_session_model",
            json!({ "session": session_id, "model": chosen }),
        );
    }

    pub fn set_session_model_effort(
        &self,
        session_id: SessionId,
        chosen: ModelInfo,
        effort: Option<String>,
    ) {
        self.call_or_log(
            "set_session_model_effort",
            json!({ "session": session_id, "model": chosen, "effort": effort }),
        );
    }

    pub fn set_session_effort(&self, session_id: SessionId, effort: Option<String>) {
        self.call_or_log(
            "set_session_effort",
            json!({ "session": session_id, "effort": effort }),
        );
    }

    pub fn set_session_provider(&self, session_id: SessionId, kind: ProviderKind) {
        self.call_or_log(
            "set_session_provider",
            json!({ "session": session_id, "provider": kind }),
        );
    }

    pub fn ensure_models_loaded(&self, session_id: SessionId) {
        self.call_or_log("ensure_models_loaded", json!({ "session": session_id }));
    }

    pub fn ensure_agent_models_loaded(&self, kind: ProviderKind) {
        self.call_or_log("ensure_agent_models_loaded", json!({ "provider": kind }));
    }

    pub fn refresh_agent_models(&self, kind: ProviderKind) {
        self.call_or_log(
            "refresh_agent_models",
            json!({ "provider": kind, "force": true }),
        );
    }

    pub fn ensure_agent_model_efforts_loaded(&self, kind: ProviderKind, model: &ModelInfo) {
        self.call_or_log(
            "ensure_agent_model_efforts_loaded",
            json!({ "provider": kind, "model": model }),
        );
    }

    pub fn on_window_focus(&self, focused: bool) {
        if !focused {
            return;
        }
        self.inner.with(|inner| {
            inner.file_index.borrow_mut().clear();
            inner.skill_cache.borrow_mut().clear();
        });
        if let Some(workspace) = self.active_workspace() {
            self.refresh_git_checkout(workspace);
        }
    }
}
