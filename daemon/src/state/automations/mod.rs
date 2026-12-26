//! Scheduled automations: definitions, due evaluation, dispatch and run history.

mod due;
mod file;
pub mod model;
pub mod schedule;

pub use due::DueDecision;
pub use file::AUTOMATIONS_FILE;
pub(super) use file::{load_from as load_automations_file, prune_runs};
pub use model::*;
pub use schedule::{
    SchedulePreset, classify_cron, local_timezone, next_occurrence_ms, normalize_timezone,
    previous_occurrence_ms, validate_cron,
};

use super::*;
use helpers::{now_unix_millis, truncate_chars};

/// At most this many automation runs may be in flight at once.
const MAX_CONCURRENT_AUTOMATION_RUNS: usize = 3;

fn canonical_cron(cron: &str) -> String {
    cron.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Store {
    pub fn automations_signal(&self) -> Signal<Vec<Automation>> {
        self.inner.with(|i| i.automations)
    }

    pub fn automation_runs_signal(&self) -> Signal<Vec<AutomationRun>> {
        self.inner.with(|i| i.automation_runs)
    }

    pub fn automations_open_signal(&self) -> Signal<bool> {
        self.inner.with(|i| i.automations_open)
    }

    pub fn open_automations(&self) {
        self.automations_open_signal().set_silent(true);
    }

    pub fn close_automations(&self) {
        self.automations_open_signal().set_silent(false);
    }

    pub fn toggle_automations(&self) {
        let open = self.automations_open_signal().with_untracked(|open| *open);
        self.automations_open_signal().set_silent(!open);
    }

    /// Wraps an automation's run lookup; newest runs are returned first.
    pub fn automation_runs_for(&self, id: AutomationId) -> Vec<AutomationRun> {
        self.automation_runs_signal().with_untracked(|runs| {
            runs.iter()
                .rev()
                .filter(|run| run.automation_id == id)
                .cloned()
                .collect()
        })
    }

    /// Select the session produced by an automation run (and close the window).
    pub fn focus_session(&self, session_id: SessionId) -> bool {
        let workspace = self.workspaces_signal().with_untracked(|list| {
            list.iter().copied().find(|workspace| {
                workspace
                    .sessions
                    .with_untracked(|sessions| sessions.iter().any(|entry| entry.id == session_id))
            })
        });
        let Some(workspace) = workspace else {
            return false;
        };
        self.select_in_workspace(workspace, session_id);
        self.close_automations();
        true
    }

    fn validate_automation_input(
        &self,
        input: &AutomationInput,
    ) -> Result<AutomationInput, String> {
        let name = input.name.trim().to_owned();
        if name.is_empty() {
            return Err(tr("Enter an automation name.", "请输入定时任务名称。"));
        }
        let prompt = input.prompt.trim().to_owned();
        if prompt.is_empty() {
            return Err(tr(
                "Enter the prompt this automation sends.",
                "请输入定时任务要发送的内容。",
            ));
        }
        if self
            .workspace_by_path(input.workspace_path.trim())
            .is_none()
        {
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
            return Err(tr(
                "Pick a valid permission mode.",
                "请选择有效的权限模式。",
            ));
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
        validate_cron(&input.cron)?;
        let timezone = local_timezone();
        schedule::next_occurrence_ms(&input.cron, &timezone, now_unix_millis())?;
        let model = input.model.clone().filter(|model| !model.id.is_empty());
        let effort = input
            .effort
            .as_deref()
            .map(str::trim)
            .filter(|effort| !effort.is_empty())
            .map(str::to_owned);
        Ok(AutomationInput {
            name,
            prompt,
            workspace_path: input.workspace_path.trim().to_owned(),
            provider: input.provider.clone(),
            model,
            effort,
            permission_mode: permission.as_str().to_owned(),
            cron: canonical_cron(&input.cron),
            enabled: input.enabled,
        })
    }

    pub fn create_automation(&self, input: AutomationInput) -> Result<AutomationId, String> {
        let input = self.validate_automation_input(&input)?;
        let now = now_unix_millis();
        let timezone = local_timezone();
        let next_run_at = schedule::next_occurrence_ms(&input.cron, &timezone, now)?;
        let id = self.inner.with(|i| {
            let id = i.next_automation_id;
            i.next_automation_id += 1;
            id
        });
        let automation = Automation {
            id,
            name: input.name,
            prompt: input.prompt,
            workspace_path: input.workspace_path,
            provider: input.provider,
            model: input.model,
            effort: input.effort,
            permission_mode: input.permission_mode,
            cron: input.cron,
            timezone,
            enabled: input.enabled,
            missed_run_grace_minutes: DEFAULT_MISSED_RUN_GRACE_MINUTES,
            next_run_at,
            last_run_at: None,
            created_at: now,
            updated_at: now,
        };
        self.automations_signal()
            .update(|list| list.push(automation));
        self.save_automations();
        Ok(id)
    }

    pub fn update_automation(
        &self,
        id: AutomationId,
        input: AutomationInput,
    ) -> Result<(), String> {
        let input = self.validate_automation_input(&input)?;
        let now = now_unix_millis();
        let existing = self
            .automations_signal()
            .with_untracked(|list| list.iter().find(|item| item.id == id).cloned())
            .ok_or_else(|| tr("Automation not found.", "定时任务不存在。"))?;
        let schedule_changed = existing.cron != input.cron;
        let reenabled = input.enabled && !existing.enabled;
        let past_due = input.enabled && existing.next_run_at <= now;
        let next_run_at = if schedule_changed || reenabled || past_due {
            schedule::next_occurrence_ms(&input.cron, &existing.timezone, now)?
        } else {
            existing.next_run_at
        };
        self.automations_signal().update(|list| {
            if let Some(item) = list.iter_mut().find(|item| item.id == id) {
                item.name = input.name;
                item.prompt = input.prompt;
                item.workspace_path = input.workspace_path;
                item.provider = input.provider;
                item.model = input.model;
                item.effort = input.effort;
                item.permission_mode = input.permission_mode;
                item.cron = input.cron;
                item.enabled = input.enabled;
                item.next_run_at = next_run_at;
                item.updated_at = now;
            }
        });
        self.save_automations();
        Ok(())
    }

    pub fn delete_automation(&self, id: AutomationId) {
        let now = now_unix_millis();
        self.automation_runs_signal().update(|runs| {
            for run in runs.iter_mut() {
                if run.automation_id == id && run.status.is_active() {
                    run.status = AutomationRunStatus::Cancelled;
                    run.finished_at = Some(now);
                    run.error = Some(tr("Automation was deleted.", "定时任务已删除。"));
                }
            }
        });
        self.automation_runs_signal()
            .update(|runs| runs.retain(|run| run.automation_id != id));
        self.automations_signal()
            .update(|list| list.retain(|item| item.id != id));
        self.save_automations();
    }

    pub fn set_automation_enabled(&self, id: AutomationId, enabled: bool) {
        let now = now_unix_millis();
        let existing = self
            .automations_signal()
            .with_untracked(|list| list.iter().find(|item| item.id == id).cloned());
        let Some(existing) = existing else {
            return;
        };
        if existing.enabled == enabled {
            return;
        }
        let next_run_at = if enabled {
            match schedule::next_occurrence_ms(&existing.cron, &existing.timezone, now) {
                Ok(next) => next,
                Err(_) => existing.next_run_at,
            }
        } else {
            existing.next_run_at
        };
        self.automations_signal().update(|list| {
            if let Some(item) = list.iter_mut().find(|item| item.id == id) {
                item.enabled = enabled;
                item.next_run_at = next_run_at;
                item.updated_at = now;
            }
        });
        self.save_automations();
    }

    pub fn run_automation_now(&self, id: AutomationId) -> Result<AutomationRunId, String> {
        let automation = self
            .automations_signal()
            .with_untracked(|list| list.iter().find(|item| item.id == id).cloned())
            .ok_or_else(|| tr("Automation not found.", "定时任务不存在。"))?;
        if self.has_active_automation_run(id) {
            return Err(tr(
                "This automation is already running.",
                "该定时任务正在运行中。",
            ));
        }
        let now = now_unix_millis();
        Ok(self.dispatch_automation_run(&automation, AutomationRunTrigger::Manual, now))
    }

    /// Scheduler tick: advances schedules and starts anything due.
    pub fn evaluate_due_automations(&self) {
        let now = now_unix_millis();
        let snapshot = self
            .automations_signal()
            .with_untracked(|list| list.clone());
        for automation in snapshot {
            match due::decide_due(&automation, now) {
                DueDecision::NotDue => {}
                DueDecision::Invalid => {
                    self.automations_signal().update(|list| {
                        if let Some(item) = list.iter_mut().find(|item| item.id == automation.id) {
                            item.enabled = false;
                            item.updated_at = now;
                        }
                    });
                    self.record_finished_run(
                        automation.id,
                        automation.next_run_at,
                        AutomationRunTrigger::Scheduled,
                        AutomationRunStatus::Skipped,
                        Some(tr(
                            "The stored schedule is invalid; the automation was disabled.",
                            "存储的调度表达式无效，已停用该定时任务。",
                        )),
                    );
                }
                DueDecision::Run {
                    scheduled_for,
                    next_run_at,
                } => {
                    self.advance_automation_schedule(automation.id, next_run_at);
                    if self.has_active_automation_run(automation.id) {
                        self.record_finished_run(
                            automation.id,
                            scheduled_for,
                            AutomationRunTrigger::Scheduled,
                            AutomationRunStatus::Skipped,
                            Some(tr(
                                "The previous run is still in progress.",
                                "上一次运行尚未结束。",
                            )),
                        );
                        continue;
                    }
                    if self.active_automation_run_count() >= MAX_CONCURRENT_AUTOMATION_RUNS {
                        self.record_finished_run(
                            automation.id,
                            scheduled_for,
                            AutomationRunTrigger::Scheduled,
                            AutomationRunStatus::Skipped,
                            Some(tr(
                                "Too many automations are running.",
                                "同时运行的定时任务过多。",
                            )),
                        );
                        continue;
                    }
                    self.dispatch_automation_run(
                        &automation,
                        AutomationRunTrigger::Scheduled,
                        scheduled_for,
                    );
                }
                DueDecision::Skip {
                    scheduled_for,
                    next_run_at,
                } => {
                    self.advance_automation_schedule(automation.id, next_run_at);
                    self.record_finished_run(
                        automation.id,
                        scheduled_for,
                        AutomationRunTrigger::Scheduled,
                        AutomationRunStatus::Skipped,
                        Some(tr(
                            "The missed run was past its grace window.",
                            "错过的运行已超出补跑时限。",
                        )),
                    );
                }
            }
        }
    }

    fn advance_automation_schedule(&self, id: AutomationId, next_run_at: u64) {
        self.automations_signal().update(|list| {
            if let Some(item) = list.iter_mut().find(|item| item.id == id) {
                item.next_run_at = next_run_at;
            }
        });
        self.save_automations();
    }

    fn has_active_automation_run(&self, automation_id: AutomationId) -> bool {
        self.automation_runs_signal().with_untracked(|runs| {
            runs.iter()
                .any(|run| run.automation_id == automation_id && run.status.is_active())
        })
    }

    fn active_automation_run_count(&self) -> usize {
        self.automation_runs_signal()
            .with_untracked(|runs| runs.iter().filter(|run| run.status.is_active()).count())
    }

    fn next_run_id(&self) -> AutomationRunId {
        self.inner.with(|i| {
            let id = i.next_automation_run_id;
            i.next_automation_run_id += 1;
            id
        })
    }

    fn push_run(&self, run: AutomationRun) -> AutomationRunId {
        let id = run.id;
        self.automation_runs_signal().update(|runs| {
            runs.push(run);
            file::prune_runs(runs);
        });
        id
    }

    fn record_finished_run(
        &self,
        automation_id: AutomationId,
        scheduled_for: u64,
        trigger: AutomationRunTrigger,
        status: AutomationRunStatus,
        error: Option<String>,
    ) -> AutomationRunId {
        let now = now_unix_millis();
        let id = self.next_run_id();
        self.push_run(AutomationRun {
            id,
            automation_id,
            scheduled_for,
            trigger,
            status,
            session_id: None,
            started_at: (status == AutomationRunStatus::Running).then_some(now),
            finished_at: Some(now),
            error,
        });
        self.save_automations();
        id
    }

    fn finish_run(
        &self,
        run_id: AutomationRunId,
        status: AutomationRunStatus,
        error: Option<String>,
    ) {
        let now = now_unix_millis();
        self.automation_runs_signal().update(|runs| {
            if let Some(run) = runs.iter_mut().find(|run| run.id == run_id) {
                run.status = status;
                run.finished_at = Some(now);
                if error.is_some() {
                    run.error = error;
                }
            }
        });
        self.save_automations();
    }

    /// Finish the active run attached to `session_id`, if any. Called by the
    /// event layer when a turn, spawn or process settles.
    pub(in crate::state) fn finish_automation_run_for_session(
        &self,
        session_id: SessionId,
        status: AutomationRunStatus,
        error: Option<String>,
    ) {
        let run_id = self.automation_runs_signal().with_untracked(|runs| {
            runs.iter()
                .rev()
                .find(|run| run.session_id == Some(session_id) && run.status.is_active())
                .map(|run| run.id)
        });
        let Some(run_id) = run_id else {
            return;
        };
        self.finish_run(run_id, status, error);
    }

    fn dispatch_automation_run(
        &self,
        automation: &Automation,
        trigger: AutomationRunTrigger,
        scheduled_for: u64,
    ) -> AutomationRunId {
        let now = now_unix_millis();
        let run_id = self.next_run_id();
        self.push_run(AutomationRun {
            id: run_id,
            automation_id: automation.id,
            scheduled_for,
            trigger,
            status: AutomationRunStatus::Queued,
            session_id: None,
            started_at: None,
            finished_at: None,
            error: None,
        });
        let fail = |message: String| {
            self.finish_run(run_id, AutomationRunStatus::Failed, Some(message));
        };
        let Some(kind) = automation.provider_kind() else {
            fail(tr("Unknown agent.", "未知的智能体。"));
            return run_id;
        };
        let Some(workspace) = self.workspace_by_path(&automation.workspace_path) else {
            fail(tr(
                "The automation's workspace is not open.",
                "该定时任务的工作区尚未打开。",
            ));
            return run_id;
        };
        if !self.is_agent_available(kind) {
            fail(tr(
                "The automation's agent is not available.",
                "该定时任务的智能体当前不可用。",
            ));
            return run_id;
        }
        let permission = automation.permission();
        if !provider::provider(kind)
            .permission_modes()
            .contains(&permission)
        {
            fail(tr(
                "The automation's agent no longer supports its permission mode.",
                "该定时任务的智能体已不支持其权限模式。",
            ));
            return run_id;
        }
        let cwd = PathBuf::from(&automation.workspace_path);
        let entry = self.create_session_entry(
            &cwd,
            None,
            false,
            kind,
            Some(automation.name.clone()),
            TitleSource::User,
            TitleStage::Refined,
            now,
            automation.model.clone(),
            automation.effort.clone(),
            Some(permission.as_str().to_owned()),
            None,
            None,
            false,
            false,
            false,
        );
        entry.model.meta.update(|meta| {
            meta.automation_id = Some(automation.id);
        });
        self.register_background_session_in(workspace, entry);
        if !self.send_message_with_attachments(entry.id, &automation.prompt, Vec::new()) {
            fail(tr(
                "Could not start the agent for this run.",
                "无法为本次运行启动智能体。",
            ));
            return run_id;
        }
        self.automation_runs_signal().update(|runs| {
            if let Some(run) = runs.iter_mut().find(|run| run.id == run_id) {
                run.status = AutomationRunStatus::Running;
                run.session_id = Some(entry.id);
                run.started_at = Some(now);
            }
        });
        self.automations_signal().update(|list| {
            if let Some(item) = list.iter_mut().find(|item| item.id == automation.id) {
                item.last_run_at = Some(now);
            }
        });
        self.save_automations();
        run_id
    }

    /// Persist once; run records are pruned by `push_run`.
    pub(super) fn save_automations(&self) {
        let dir = self.inner.with(|i| i.data_dir.clone());
        let Some(dir) = dir else {
            return;
        };
        let automations = self
            .automations_signal()
            .with_untracked(|list| list.clone());
        let runs = self
            .automation_runs_signal()
            .with_untracked(|runs| runs.clone());
        let file = file::AutomationFile {
            schema_version: file::SCHEMA_VERSION,
            automations,
            runs,
        };
        if let Err(error) = file::save_to(&dir, &file) {
            log::warn!("Failed to save {AUTOMATIONS_FILE}: {error}");
        }
    }
}

/// Error recorded when the app restarted with an unfinished run.
pub(super) fn interrupted_run_error() -> String {
    tr(
        "The app closed before this run finished.",
        "应用在本次运行完成前已关闭。",
    )
}

/// Mark unfinished runs from a previous process as failed; returns whether any changed.
pub(super) fn recover_interrupted_runs(runs: &mut [AutomationRun], now: u64) -> bool {
    let mut changed = false;
    for run in runs {
        if run.status.is_active() {
            run.status = AutomationRunStatus::Failed;
            run.finished_at = Some(now);
            run.error = Some(interrupted_run_error());
            changed = true;
        }
    }
    changed
}

/// Error text for a failed automation turn.
pub(in crate::state) fn automation_turn_error(result_text: &str) -> String {
    let trimmed = result_text.trim();
    if trimmed.is_empty() {
        tr("The turn ended with an error.", "本轮以错误结束。")
    } else {
        truncate_chars(trimmed, 300)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovers_unfinished_runs_from_a_previous_process() {
        let mut runs = vec![
            AutomationRun {
                id: 1,
                automation_id: 1,
                scheduled_for: 10,
                trigger: AutomationRunTrigger::Scheduled,
                status: AutomationRunStatus::Running,
                session_id: Some(2),
                started_at: Some(11),
                finished_at: None,
                error: None,
            },
            AutomationRun {
                id: 2,
                automation_id: 1,
                scheduled_for: 20,
                trigger: AutomationRunTrigger::Manual,
                status: AutomationRunStatus::Succeeded,
                session_id: Some(3),
                started_at: Some(21),
                finished_at: Some(22),
                error: None,
            },
        ];
        assert!(recover_interrupted_runs(&mut runs, 99));
        assert_eq!(runs[0].status, AutomationRunStatus::Failed);
        assert_eq!(runs[0].finished_at, Some(99));
        assert!(runs[0].error.is_some());
        assert_eq!(runs[1].status, AutomationRunStatus::Succeeded);
        assert_eq!(runs[1].finished_at, Some(22));
        assert!(!recover_interrupted_runs(&mut runs, 100));
    }
}
