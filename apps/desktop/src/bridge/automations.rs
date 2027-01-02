//! Automations page state and commands, with every label already formatted.

use nsh_core::element::computed;
use nsh_core::prelude::*;
use nsh_core::{DialogButton, DialogButtonStyle};

use super::store;
use crate::agent::provider::ProviderKind;
use crate::i18n::tr;
use crate::schedule_text::{describe_cron, format_local_ms};
use crate::state::{
    Automation, AutomationRun, AutomationRunStatus, AutomationRunTrigger, Store, local_timezone,
};
use crate::ui::automation_filter;

/// One past or running execution.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct RunRow {
    /// Run id.
    pub id: u32,
    /// `queued`, `running`, `succeeded`, `failed`, `skipped` or `cancelled`.
    pub status: String,
    /// Status in the interface language.
    pub status_label: String,
    /// When it was due.
    pub scheduled_for: String,
    /// Manual or scheduled.
    pub trigger: String,
    /// The session it produced, when one exists.
    pub has_session: bool,
    /// Why it failed.
    pub error: Option<String>,
}

/// One automation.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct TaskRow {
    /// Automation id.
    pub id: u32,
    /// Name.
    pub name: String,
    /// Schedule, workspace and agent.
    pub summary: String,
    /// Next run, or "Paused".
    pub next_run: String,
    /// Scheduled runs are on.
    pub enabled: bool,
    /// A run is queued or running.
    pub running: bool,
    /// Runs, newest first.
    pub runs: Vec<RunRow>,
}

/// What the automations page shows.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct AutomationsState {
    /// Every automation.
    pub tasks: Vec<TaskRow>,
    /// The automation picked in the sidebar.
    pub selected: Option<u32>,
    /// The machine's time zone.
    pub timezone: String,
}

fn id32(id: u64) -> u32 {
    u32::try_from(id).unwrap_or(u32::MAX)
}

fn run_row(run: &AutomationRun) -> RunRow {
    let status = match run.status {
        AutomationRunStatus::Queued => "queued",
        AutomationRunStatus::Running => "running",
        AutomationRunStatus::Succeeded => "succeeded",
        AutomationRunStatus::Failed => "failed",
        AutomationRunStatus::Skipped => "skipped",
        AutomationRunStatus::Cancelled => "cancelled",
    };
    RunRow {
        id: id32(run.id),
        status: status.to_owned(),
        status_label: run_status_label(run.status),
        scheduled_for: format_local_ms(run.scheduled_for),
        trigger: match run.trigger {
            AutomationRunTrigger::Manual => tr("Manual", "手动"),
            AutomationRunTrigger::Scheduled => tr("Scheduled", "计划运行"),
        },
        has_session: run.session_id.is_some(),
        error: run.error.clone().filter(|error| !error.is_empty()),
    }
}

fn task_row(store: Store, task: &Automation, runs: &[AutomationRun]) -> TaskRow {
    let runs: Vec<&AutomationRun> = runs
        .iter()
        .rev()
        .filter(|run| run.automation_id == task.id)
        .collect();
    let zone = if task.timezone == local_timezone() {
        String::new()
    } else {
        format!(" {}", task.timezone)
    };
    let next_run = if task.enabled {
        format!(
            "{} {}",
            tr("Next run", "下次运行"),
            format_local_ms(task.next_run_at)
        )
    } else {
        tr("Paused", "已停用")
    };
    TaskRow {
        id: id32(task.id),
        name: task.name.clone(),
        summary: format!(
            "{}{zone}   ·   {}   /   {}",
            describe_cron(&task.cron),
            workspace_display_name(store, &task.workspace_path),
            task.provider_kind()
                .map(ProviderKind::display_name)
                .unwrap_or(&task.provider)
        ),
        next_run,
        enabled: task.enabled,
        running: runs.iter().any(|run| run.status.is_active()),
        runs: runs.into_iter().map(run_row).collect(),
    }
}

fn automations_state(store: Store) -> AutomationsState {
    let runs = store.automation_runs_signal().get();
    AutomationsState {
        tasks: store
            .automations_signal()
            .get()
            .iter()
            .map(|task| task_row(store, task, &runs))
            .collect(),
        selected: automation_filter(store).get().map(id32),
        timezone: local_timezone(),
    }
}

fn run_status_label(status: AutomationRunStatus) -> String {
    match status {
        AutomationRunStatus::Queued => tr("Queued", "排队中"),
        AutomationRunStatus::Running => tr("Running", "运行中"),
        AutomationRunStatus::Succeeded => tr("Succeeded", "成功"),
        AutomationRunStatus::Failed => tr("Failed", "失败"),
        AutomationRunStatus::Skipped => tr("Skipped", "已跳过"),
        AutomationRunStatus::Cancelled => tr("Cancelled", "已取消"),
    }
}

fn workspace_display_name(store: Store, path: &str) -> String {
    store
        .workspaces_signal()
        .with(|list| {
            list.iter()
                .find(|workspace| {
                    workspace.bot_owner.is_none() && workspace.path.get().as_ref() == path
                })
                .map(crate::ui::sidebar::workspace_display_name)
        })
        .unwrap_or_else(|| {
            std::path::Path::new(path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(path)
                .to_owned()
        })
}

fn confirm_delete_automation(store: Store, task: Automation) {
    let name = task.name.clone();
    spawn(async move {
        let answer = nsh_core::element::dialog(AlertDialogRequest {
            id: 0,
            title: Some(if crate::i18n::chinese() { format!("删除“{name}”？") } else { format!("Delete {name}?") }),
            message: Some(tr("The schedule will stop immediately. No new sessions will be started by this automation.", "计划将立即停止，此定时任务不再创建新会话。")),
            buttons: vec![DialogButton { text: tr("Cancel", "取消"), style: DialogButtonStyle::Cancel },
                DialogButton { text: tr("Delete", "删除"), style: DialogButtonStyle::Destructive }],
            cancelable: true, sheet: false, input: None,
        }).await;
        if answer.index == 1 {
            store.delete_automation(task.id);
        }
    });
}

/// Automations page state and commands.
#[module]
pub struct Automations;

#[module]
impl Automations {
    /// The page's live state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<AutomationsState> {
        let store = store();
        computed(move || automations_state(store))
    }

    /// Runs an automation now.
    pub async fn run(id: u32) -> Result<(), String> {
        store().run_automation_now(u64::from(id)).await.map(|_| ())
    }

    /// Turns the schedule on or off.
    pub fn set_enabled(id: u32, enabled: bool, _cx: &mut ModuleCx) {
        store().set_automation_enabled(u64::from(id), enabled);
    }

    /// Asks before deleting an automation.
    pub fn confirm_delete(id: u32, _cx: &mut ModuleCx) {
        let store = store();
        let task = store
            .automations_signal()
            .with_untracked(|list| list.iter().find(|task| task.id == u64::from(id)).cloned());
        if let Some(task) = task {
            confirm_delete_automation(store, task);
        }
    }

    /// Opens the session a run produced.
    pub fn open_session(run: u32, _cx: &mut ModuleCx) {
        let store = store();
        let session = store.automation_runs_signal().with_untracked(|runs| {
            runs.iter()
                .find(|item| item.id == u64::from(run))
                .and_then(|item| item.session_id)
        });
        if let Some(session) = session {
            store.focus_session(session);
        }
    }
}
