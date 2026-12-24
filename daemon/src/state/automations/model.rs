//! Scheduled automation definitions and run records.

use serde::{Deserialize, Serialize};

use crate::agent::events::{ModelInfo, PermissionMode};
use crate::agent::provider::ProviderKind;

use crate::state::SessionId;

pub type AutomationId = u64;
pub type AutomationRunId = u64;

/// Default grace window after a missed occurrence still runs once.
pub const DEFAULT_MISSED_RUN_GRACE_MINUTES: u32 = 30;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Automation {
    pub id: AutomationId,
    pub name: String,
    pub prompt: String,
    /// Target workspace folder (absolute path, as stored by the workspace).
    pub workspace_path: String,
    /// Provider name (`claude`, `pi`, `codex`, ...).
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// Provider-neutral permission mode name.
    pub permission_mode: String,
    /// Canonical 5-field cron expression.
    pub cron: String,
    /// IANA timezone name the schedule is evaluated in.
    pub timezone: String,
    pub enabled: bool,
    #[serde(default = "default_grace_minutes")]
    pub missed_run_grace_minutes: u32,
    /// Next occurrence (Unix milliseconds UTC), advanced after each evaluation.
    pub next_run_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run_at: Option<u64>,
    pub created_at: u64,
    pub updated_at: u64,
}

fn default_grace_minutes() -> u32 {
    DEFAULT_MISSED_RUN_GRACE_MINUTES
}

impl Automation {
    pub fn provider_kind(&self) -> Option<ProviderKind> {
        ProviderKind::from_name(&self.provider)
    }

    pub fn permission(&self) -> PermissionMode {
        PermissionMode::from_name(&self.permission_mode).unwrap_or(PermissionMode::Ask)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutomationRunStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Skipped,
    Cancelled,
}

impl AutomationRunStatus {
    pub fn is_active(self) -> bool {
        matches!(
            self,
            AutomationRunStatus::Queued | AutomationRunStatus::Running
        )
    }

    pub fn is_final(self) -> bool {
        !self.is_active()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutomationRunTrigger {
    Scheduled,
    Manual,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutomationRun {
    pub id: AutomationRunId,
    pub automation_id: AutomationId,
    /// Planned occurrence time (Unix milliseconds UTC); for manual runs, the request time.
    pub scheduled_for: u64,
    pub trigger: AutomationRunTrigger,
    pub status: AutomationRunStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<SessionId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// What creating or editing an automation needs from the UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutomationInput {
    pub name: String,
    pub prompt: String,
    pub workspace_path: String,
    pub provider: String,
    pub model: Option<ModelInfo>,
    pub effort: Option<String>,
    pub permission_mode: String,
    pub cron: String,
    pub enabled: bool,
}
