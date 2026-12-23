//! Permission-mode synchronization and tool-approval transactions.
//!
//! Owns the permission state machine spread across `SessionRuntime`:
//! auto-approval of tool requests, agent-reported mode changes, in-flight
//! mode switches and fallbacks, and the user-facing mode actions.

use super::*;

/// Outcome of an agent accepting an in-flight permission-mode switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SwitchSucceeded {
    Ignore,
    Applied {
        requested: PermissionMode,
    },
    Downgraded {
        requested: PermissionMode,
        reported: PermissionMode,
    },
}

/// ACP agents that multiplex multiple-choice questions through
/// `session/request_permission` (Command Code's `ask_user_question`) offer
/// only `allow_once` options; normal approvals always include reject options.
fn is_choice_prompt(options: &[crate::agent::events::PermissionOption]) -> bool {
    !options.is_empty() && options.iter().all(|option| option.kind == "allow_once")
}

fn switch_succeeded(
    pending: Option<&(String, PermissionMode)>,
    report: Option<PermissionMode>,
    request_id: &str,
) -> SwitchSucceeded {
    let Some((pending_id, requested)) = pending else {
        return SwitchSucceeded::Ignore;
    };
    if pending_id != request_id {
        return SwitchSucceeded::Ignore;
    }
    match report {
        Some(reported) if reported != *requested => SwitchSucceeded::Downgraded {
            requested: *requested,
            reported,
        },
        _ => SwitchSucceeded::Applied {
            requested: *requested,
        },
    }
}

/// Outcome of an agent rejecting an in-flight permission-mode switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SwitchFailed {
    /// No matching in-flight request; runtime state stays untouched.
    Ignore,
    /// Matching request cleared; the fallback equals the desired mode.
    Cleared,
    Busy,
    Retry,
    RolledBack { fallback: PermissionMode },
}

struct FailedSwitch<'a> {
    pending: Option<(&'a str, PermissionMode)>,
    report: Option<PermissionMode>,
    reported: Option<PermissionMode>,
    desired: PermissionMode,
    busy: bool,
    default_mode: PermissionMode,
    default_supported: bool,
    request_id: &'a str,
}

fn fail_switch(input: FailedSwitch<'_>) -> SwitchFailed {
    let Some((pending_id, requested)) = input.pending else {
        return SwitchFailed::Ignore;
    };
    if pending_id != input.request_id {
        return SwitchFailed::Ignore;
    }
    let reported = input.report.or(input.reported);
    if input.busy {
        return SwitchFailed::Busy;
    }
    if input.desired != requested {
        return SwitchFailed::Retry;
    }
    let fallback = reported.unwrap_or({
        if input.default_supported {
            input.default_mode
        } else {
            PermissionMode::Ask
        }
    });
    if fallback == input.desired {
        SwitchFailed::Cleared
    } else {
        SwitchFailed::RolledBack { fallback }
    }
}

/// Reset permission-mode protocol state when a process ends or switches provider.
pub(super) fn reset_permission_runtime(rt: &mut SessionRuntime) {
    rt.permission_config_id = None;
    rt.agent_permission_modes.clear();
    rt.permission_capability_known = false;
    rt.reported_permission_mode = None;
    rt.pending_permission_request = None;
    rt.pending_permission_report = None;
    rt.permission_retry_on_idle = false;
}

impl Store {
    /// Sends a permission-mode switch to an ACP agent when the desired mode
    /// differs from the reported one and the agent advertises it natively.
    /// Returns whether a mode write is still pending (in flight or deferred
    /// until the running turn settles), which holds user prompts.
    pub(super) fn send_permission_mode_if_needed(&self, session_id: SessionId) -> bool {
        let action = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return (None, false);
            };
            if !rt.provider.defers_permission_mode_until_session() || !rt.session_ready {
                return (None, false);
            }
            if rt.pending_permission_request.is_some() {
                return (None, true);
            }
            let desired = rt.model.meta.get_untracked().permission_mode;
            if rt.permission_retry_on_idle {
                if rt.reported_permission_mode == Some(desired) {
                    rt.permission_retry_on_idle = false;
                    return (None, false);
                }
                return (None, true);
            }
            if rt.reported_permission_mode == Some(desired) {
                return (None, false);
            }
            if !rt.agent_permission_modes.contains(&desired) {
                return (None, false);
            }
            let Some(process) = rt.process.clone() else {
                return (None, false);
            };
            let stored_id = rt
                .model
                .meta
                .get_untracked()
                .session_id
                .or_else(|| rt.reducer.session_id().map(str::to_owned));
            let Some(stored_id) = stored_id else {
                return (None, false);
            };
            let Some((request_id, line)) = rt.provider.set_permission_mode_line(
                Some(&stored_id),
                rt.permission_config_id.as_deref(),
                desired,
            ) else {
                return (None, false);
            };
            rt.pending_permission_request = Some((request_id, desired));
            rt.pending_permission_report = None;
            (Some((process, line)), true)
        });
        if let Some((process, line)) = action.0 {
            process.send_line(line);
        }
        action.1
    }

    /// Retry a permission-mode write deferred at turn end, then flush prompts
    /// and queued phone messages once no mode write is blocking them.
    pub(super) fn resume_permission_mode_after_turn(
        &self,
        session_id: SessionId,
        model: SessionModel,
    ) {
        self.inner.with(|i| {
            if let Some(rt) = i.runtime.get_mut(&session_id) {
                rt.permission_retry_on_idle = false;
            }
        });
        self.continue_after_permission_sync(session_id, model);
    }

    /// Continue prompt delivery and queued phone messages when no permission
    /// mode request or retry is blocking the session.
    pub(super) fn continue_after_permission_sync(
        &self,
        session_id: SessionId,
        model: SessionModel,
    ) {
        if self.send_permission_mode_if_needed(session_id) {
            return;
        }
        self.flush_pending_texts(session_id, model);
        self.drain_queued(session_id);
    }

    /// The user made a choice for a permission request.
    pub fn respond_permission(&self, session_id: SessionId, decision: PermissionDecision) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let Some(pending) = model.permission.get_untracked() else {
            return;
        };
        let allow = !matches!(decision, PermissionDecision::Deny);
        let always =
            decision == PermissionDecision::AllowAlways && !is_choice_prompt(&pending.options);
        let changes = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return Vec::new();
            };
            if always {
                rt.allowed_tools.insert(pending.tool_name.clone());
            }
            if let Some(process) = &rt.process {
                let line = rt.provider.permission_line(&provider::PermissionAnswer {
                    request_id: &pending.request_id,
                    raw_id: pending.raw_id.as_ref(),
                    input: &pending.input,
                    options: &pending.options,
                    allow,
                    always,
                    message: "The user declined this action.",
                });
                if let Some(line) = line {
                    process.send_line(line);
                }
            }
            rt.reducer.permission_decision(&pending.request_id, allow)
        });
        self.apply_changes(model, changes);
        model.permission.set(None);
        model.meta.update(|m| {
            if m.status == SessionStatus::WaitingPermission {
                m.status = SessionStatus::Running;
            }
        });
    }

    /// Choose a permission mode for a session. Switching to Full access asks
    /// for confirmation first; switching back to Ask applies immediately.
    pub fn request_session_permission_mode(&self, session_id: SessionId, mode: PermissionMode) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let meta = model.meta.get_untracked();
        if !model.permission_modes.with_untracked(|modes| modes.contains(&mode))
            || meta.permission_mode == mode
        {
            return;
        }
        if mode != PermissionMode::FullAccess {
            self.set_session_permission_mode(session_id, mode);
            return;
        }
        let store = *self;
        self.owner.run(|| {
            spawn(async move {
                let answer = nsh_core::element::dialog(AlertDialogRequest {
                    id: 0,
                    title: Some(tr("Enable Full access?", "开启完全访问？")),
                    message: Some(tr(
                        "Full access lets the agent run tools and change files without asking for approval. Only use it for trusted tasks.",
                        "完全访问将允许智能体直接运行工具和修改文件，不再弹出审批。请仅在信任的任务中开启。",
                    )),
                    buttons: vec![
                        DialogButton {
                            text: tr("Cancel", "取消"),
                            style: DialogButtonStyle::Cancel,
                        },
                        DialogButton {
                            text: tr("Enable Full access", "开启完全访问"),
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

    /// Apply a supported permission mode to a session. Providers that bake the
    /// mode into their process start (Claude, Codex) pick it up on the next
    /// spawn; ACP providers enforce Full access by auto-answering requests.
    pub fn set_session_permission_mode(&self, session_id: SessionId, mode: PermissionMode) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let meta = model.meta.get_untracked();
        if !model.permission_modes.with_untracked(|modes| modes.contains(&mode))
            || meta.permission_mode == mode
        {
            return;
        }
        model.meta.update(|m| m.permission_mode = mode);
        if mode == PermissionMode::FullAccess && model.permission.get_untracked().is_some() {
            self.respond_permission(session_id, PermissionDecision::AllowOnce);
        }
        self.send_permission_mode_if_needed(session_id);
        self.save_state();
    }
    /// Handle a permission request: auto-allow in Full access or for
    /// always-allowed tools, otherwise surface it as a pending approval.
    pub(super) fn handle_permission_request_event(
        &self,
        session_id: SessionId,
        model: SessionModel,
        event: &AgentEvent,
    ) {
        let AgentEvent::PermissionRequest {
            request_id,
            raw_id,
            tool_name,
            input,
            description,
            tool_use_id,
            options,
        } = event
        else {
            return;
        };
        let permission_mode = model.meta.get_untracked().permission_mode;
        let (full_access_confirmed, tool_allowed) = self.inner.with(|i| {
            let Some(rt) = i.runtime.get(&session_id) else {
                return (false, false);
            };
            let tool_allowed = rt.allowed_tools.contains(tool_name);
            let confirmed = if rt.provider.defers_permission_mode_until_session() {
                if rt.agent_permission_modes.contains(&PermissionMode::FullAccess) {
                    rt.reported_permission_mode == Some(PermissionMode::FullAccess)
                } else {
                    // Older agents without native Full access are
                    // enforced by the app answering permission requests.
                    true
                }
            } else {
                true
            };
            (confirmed, tool_allowed)
        });
        let full_access = permission_mode == PermissionMode::FullAccess && full_access_confirmed;
        let auto_allow = (full_access || tool_allowed) && !is_choice_prompt(options);
        if auto_allow {
            let always = full_access;
            self.inner.with(|i| {
                if let Some(rt) = i.runtime.get(&session_id)
                    && let Some(process) = &rt.process
                        && let Some(line) =
                            rt.provider.permission_line(&provider::PermissionAnswer {
                                request_id,
                                raw_id: raw_id.as_ref(),
                                input,
                                options,
                                allow: true,
                                always,
                                message: "",
                            })
                        {
                            process.send_line(line);
                        }
            });
            return;
        }
        let summary = permission_summary(tool_name, input, description.as_deref());
        let pending = PendingPermission {
            request_id: request_id.clone(),
            raw_id: raw_id.clone(),
            tool_name: tool_name.clone(),
            summary: summary.clone(),
            input: input.clone(),
            tool_use_id: tool_use_id.clone(),
            options: options.clone(),
        };
        let changes = self.apply_to_reducer(
            session_id,
            AgentEvent::PermissionRequest {
                request_id: request_id.clone(),
                raw_id: raw_id.clone(),
                tool_name: tool_name.clone(),
                input: input.clone(),
                description: description.clone(),
                tool_use_id: tool_use_id.clone(),
                options: options.clone(),
            },
        );
        self.apply_changes(model, changes);
        model.permission.set(Some(pending));
        model
            .meta
            .update(|m| m.status = SessionStatus::WaitingPermission);
        model.attention.set(true);
        self.maybe_notify(
            session_id,
            &format!("agent-need-{session_id}"),
            &tr("Approval required", "需要审批"),
            &format!("{tool_name} · {summary}"),
        );
    }

    /// Handle the agent listing its permission modes and current mode.
    pub(super) fn handle_permission_modes_listed(
        &self,
        session_id: SessionId,
        model: SessionModel,
        config_id: Option<String>,
        modes: Vec<PermissionMode>,
        current: Option<PermissionMode>,
    ) -> bool {
        let available = self.inner.with(|i| {
            let rt = i.runtime.get_mut(&session_id)?;
            rt.permission_config_id = config_id;
            rt.agent_permission_modes = modes;
            rt.permission_capability_known = true;
            if current.is_some() {
                rt.reported_permission_mode = current;
            }
            if rt.pending_permission_request.is_some()
                && let Some(current) = current {
                    rt.pending_permission_report = Some(current);
                }
            let provider_modes = rt.provider.permission_modes();
            let available: Vec<PermissionMode> = provider_modes
                .iter()
                .copied()
                .filter(|mode| {
                    matches!(mode, PermissionMode::Ask | PermissionMode::FullAccess)
                        || rt.agent_permission_modes.contains(mode)
                })
                .collect();
            Some((
                available,
                rt.session_ready,
                rt.pending_permission_request.is_some(),
            ))
        });
        let mut persisted = false;
        if let Some((available, ready, pending)) = available {
            if !available.is_empty() {
                model.permission_modes.set(available);
            }
            if ready && !pending
                && let Some(current) = current {
                    persisted = self.apply_reported_permission_mode(session_id, model, current);
                }
        }
        persisted
    }

    /// Handle the agent reporting its current permission mode.
    pub(super) fn handle_permission_mode_changed(
        &self,
        session_id: SessionId,
        model: SessionModel,
        mode: Option<PermissionMode>,
    ) -> bool {
        let (ready, pending) = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return (false, false);
            };
            rt.reported_permission_mode = mode;
            if rt.pending_permission_request.is_some()
                && let Some(mode) = mode {
                    rt.pending_permission_report = Some(mode);
                }
            (rt.session_ready, rt.pending_permission_request.is_some())
        });
        if ready && !pending
            && let Some(mode) = mode {
                return self.apply_reported_permission_mode(session_id, model, mode);
            }
        false
    }

    /// Sync the selected permission mode to the mode the agent reported.
    fn apply_reported_permission_mode(
        &self,
        session_id: SessionId,
        model: SessionModel,
        mode: PermissionMode,
    ) -> bool {
        let previous = model.meta.get_untracked().permission_mode;
        if previous == mode {
            return false;
        }
        model.meta.update(|m| m.permission_mode = mode);
        if previous == PermissionMode::FullAccess && mode != PermissionMode::FullAccess {
            self.push_notice(
                session_id,
                model,
                tr(
                    "The agent could not keep Full access; using its reported permission mode.",
                    "智能体未能保持完全访问，已切换为其实际的权限模式。",
                )
                .to_owned(),
                NoticeTone::Warning,
            );
        }
        true
    }

    /// Handle the agent accepting an in-flight permission-mode switch.
    pub(super) fn handle_permission_request_succeeded(
        &self,
        session_id: SessionId,
        model: SessionModel,
        request_id: String,
    ) -> bool {
        let outcome = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return SwitchSucceeded::Ignore;
            };
            let outcome = switch_succeeded(
                rt.pending_permission_request.as_ref(),
                rt.pending_permission_report,
                &request_id,
            );
            if !matches!(outcome, SwitchSucceeded::Ignore) {
                rt.pending_permission_request = None;
                rt.pending_permission_report = None;
                if let SwitchSucceeded::Applied { requested } = outcome {
                    rt.reported_permission_mode = Some(requested);
                }
            }
            outcome
        });
        match outcome {
            SwitchSucceeded::Ignore => false,
            SwitchSucceeded::Applied { .. } => {
                self.continue_after_permission_sync(session_id, model);
                false
            }
            SwitchSucceeded::Downgraded { requested, reported } => {
                let desired = model.meta.get_untracked().permission_mode;
                let mut persisted = false;
                if desired == requested {
                    if desired != reported {
                        model.meta.update(|m| m.permission_mode = reported);
                        persisted = true;
                    }
                    self.push_notice(
                        session_id,
                        model,
                        tr(
                            "The agent could not keep the selected permission mode; using its reported mode.",
                            "智能体未能保持所选权限模式，已切换为其实际模式。",
                        )
                        .to_owned(),
                        NoticeTone::Warning,
                    );
                }
                self.continue_after_permission_sync(session_id, model);
                persisted
            }
        }
    }

    /// Handle the agent rejecting an in-flight permission-mode switch.
    pub(super) fn handle_permission_request_failed(
        &self,
        session_id: SessionId,
        model: SessionModel,
        request_id: String,
        message: String,
        busy: bool,
    ) -> bool {
        let outcome = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return SwitchFailed::Ignore;
            };
            let report = rt.pending_permission_report;
            let default = rt.provider.default_permission_mode();
            let default_supported = rt
                .model
                .permission_modes
                .with_untracked(|modes| modes.contains(&default));
            let outcome = fail_switch(FailedSwitch {
                pending: rt
                    .pending_permission_request
                    .as_ref()
                    .map(|(id, mode)| (id.as_str(), *mode)),
                report,
                reported: rt.reported_permission_mode,
                desired: rt.model.meta.get_untracked().permission_mode,
                busy,
                default_mode: default,
                default_supported,
                request_id: &request_id,
            });
            if !matches!(outcome, SwitchFailed::Ignore) {
                rt.pending_permission_request = None;
                rt.pending_permission_report = None;
                rt.permission_retry_on_idle = matches!(outcome, SwitchFailed::Busy);
                if let Some(reported) = report {
                    rt.reported_permission_mode = Some(reported);
                }
                if let SwitchFailed::RolledBack { fallback } = outcome {
                    rt.model.meta.update(|m| m.permission_mode = fallback);
                }
            }
            outcome
        });
        let mut persisted = false;
        match outcome {
            SwitchFailed::Ignore | SwitchFailed::Cleared | SwitchFailed::Busy => {}
            SwitchFailed::Retry => {
                self.continue_after_permission_sync(session_id, model);
            }
            SwitchFailed::RolledBack { .. } => {
                persisted = true;
                self.push_notice(session_id, model, message, NoticeTone::Warning);
                self.continue_after_permission_sync(session_id, model);
            }
        }
        persisted
    }

    /// After the session handshake, fall back to Ask when the agent cannot
    /// honor the selected permission mode. Returns whether metadata changed.
    pub(super) fn finish_session_start_permission(
        &self,
        session_id: SessionId,
        model: SessionModel,
    ) -> bool {
        let fallback = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return false;
            };
            if !rt.provider.defers_permission_mode_until_session() {
                return false;
            }
            let desired = rt.model.meta.get_untracked().permission_mode;
            let supported = if rt.permission_capability_known {
                rt.model
                    .permission_modes
                    .with_untracked(|modes| modes.contains(&desired))
            } else {
                let baseline: Vec<PermissionMode> = rt
                    .provider
                    .permission_modes()
                    .iter()
                    .copied()
                    .filter(|mode| {
                        matches!(mode, PermissionMode::Ask | PermissionMode::FullAccess)
                    })
                    .collect();
                rt.model.permission_modes.set(baseline.clone());
                baseline.contains(&desired)
            };
            if !supported {
                rt.model
                    .meta
                    .update(|m| m.permission_mode = PermissionMode::Ask);
                return true;
            }
            false
        });
        if fallback {
            self.push_notice(
                session_id,
                model,
                tr(
                    "This agent does not support the selected permission mode; using Default permissions.",
                    "该智能体不支持所选权限模式，已切换为默认权限。",
                )
                .to_owned(),
                NoticeTone::Warning,
            );
        }
        fallback
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choice_prompts_are_detected_by_allow_once_only_options() {
        use crate::agent::events::PermissionOption;
        let option = |id: &str, kind: &str| PermissionOption {
            option_id: id.to_owned(),
            name: id.to_owned(),
            kind: kind.to_owned(),
        };
        assert!(is_choice_prompt(&[
            option("option_0", "allow_once"),
            option("option_1", "allow_once"),
        ]));
        assert!(!is_choice_prompt(&[
            option("allow_once", "allow_once"),
            option("allow_always", "allow_always"),
            option("reject_once", "reject_once"),
        ]));
        assert!(!is_choice_prompt(&[]));
    }

    #[test]
    fn succeeded_switch_only_reacts_to_matching_request() {
        use PermissionMode::{Ask, FullAccess};
        let pending = ("req".to_owned(), FullAccess);
        assert_eq!(switch_succeeded(None, None, "req"), SwitchSucceeded::Ignore);
        assert_eq!(
            switch_succeeded(Some(&pending), None, "other"),
            SwitchSucceeded::Ignore
        );
        assert_eq!(
            switch_succeeded(Some(&pending), None, "req"),
            SwitchSucceeded::Applied {
                requested: FullAccess
            }
        );
        assert_eq!(
            switch_succeeded(Some(&pending), Some(FullAccess), "req"),
            SwitchSucceeded::Applied {
                requested: FullAccess
            }
        );
        assert_eq!(
            switch_succeeded(Some(&pending), Some(Ask), "req"),
            SwitchSucceeded::Downgraded {
                requested: FullAccess,
                reported: Ask
            }
        );
    }

    fn failed_switch(
        pending: Option<(&'static str, PermissionMode)>,
        report: Option<PermissionMode>,
        reported: Option<PermissionMode>,
        desired: PermissionMode,
        busy: bool,
        default_supported: bool,
    ) -> SwitchFailed {
        fail_switch(FailedSwitch {
            pending,
            report,
            reported,
            desired,
            busy,
            default_mode: PermissionMode::AcceptEdits,
            default_supported,
            request_id: "req",
        })
    }

    #[test]
    fn failed_switch_ignores_unknown_request() {
        use PermissionMode::FullAccess;
        assert_eq!(
            failed_switch(None, None, None, FullAccess, false, true),
            SwitchFailed::Ignore
        );
        assert_eq!(
            failed_switch(
                Some(("other", FullAccess)),
                None,
                None,
                FullAccess,
                false,
                true
            ),
            SwitchFailed::Ignore
        );
    }

    #[test]
    fn failed_switch_retries_busy_or_changed_desired() {
        use PermissionMode::{Ask, FullAccess};
        assert_eq!(
            failed_switch(Some(("req", FullAccess)), None, None, Ask, true, true),
            SwitchFailed::Busy
        );
        assert_eq!(
            failed_switch(Some(("req", FullAccess)), None, None, Ask, false, true),
            SwitchFailed::Retry
        );
        // Busy takes precedence even when the desired mode also changed.
        assert_eq!(
            failed_switch(Some(("req", FullAccess)), None, None, Ask, true, true),
            SwitchFailed::Busy
        );
    }

    #[test]
    fn failed_switch_rolls_back_to_report_or_supported_default() {
        use PermissionMode::{AcceptEdits, Ask, Auto, FullAccess};
        assert_eq!(
            failed_switch(
                Some(("req", FullAccess)),
                Some(Ask),
                Some(Auto),
                FullAccess,
                false,
                true
            ),
            SwitchFailed::RolledBack { fallback: Ask }
        );
        assert_eq!(
            failed_switch(
                Some(("req", FullAccess)),
                None,
                Some(Auto),
                FullAccess,
                false,
                true
            ),
            SwitchFailed::RolledBack { fallback: Auto }
        );
        assert_eq!(
            failed_switch(Some(("req", FullAccess)), None, None, FullAccess, false, true),
            SwitchFailed::RolledBack {
                fallback: AcceptEdits
            }
        );
        assert_eq!(
            failed_switch(
                Some(("req", FullAccess)),
                None,
                None,
                FullAccess,
                false,
                false
            ),
            SwitchFailed::RolledBack { fallback: Ask }
        );
        assert_eq!(
            failed_switch(
                Some(("req", AcceptEdits)),
                None,
                None,
                AcceptEdits,
                false,
                true
            ),
            SwitchFailed::Cleared
        );
    }
}
