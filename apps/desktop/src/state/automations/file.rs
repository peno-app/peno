//! `automations.json` persistence: definitions and bounded run history.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::model::{Automation, AutomationId, AutomationRun};

pub const AUTOMATIONS_FILE: &str = "automations.json";
pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_RUNS_PER_AUTOMATION: usize = 20;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AutomationFile {
    #[serde(default)]
    pub schema_version: u32,
    #[serde(default)]
    pub automations: Vec<Automation>,
    #[serde(default)]
    pub runs: Vec<AutomationRun>,
}

pub fn automations_file(dir: &Path) -> PathBuf {
    dir.join(AUTOMATIONS_FILE)
}

/// Missing or corrupt files read as empty; definitions are re-created by the UI.
pub fn load_from(dir: &Path) -> AutomationFile {
    let Ok(text) = std::fs::read_to_string(automations_file(dir)) else {
        return AutomationFile::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

/// Atomic replace (temp file + rename).
pub fn save_to(dir: &Path, file: &AutomationFile) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let text = serde_json::to_string_pretty(file)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    let target = automations_file(dir);
    let temp = dir.join("automations.json.tmp");
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, &target)?;
    Ok(())
}

/// Keep active runs and the newest `MAX_RUNS_PER_AUTOMATION` finished runs per automation.
pub fn prune_runs(runs: &mut Vec<AutomationRun>) {
    let mut finished: HashMap<AutomationId, usize> = HashMap::new();
    let mut keep = vec![true; runs.len()];
    for (index, run) in runs.iter().enumerate().rev() {
        if run.status.is_active() {
            continue;
        }
        let count = finished.entry(run.automation_id).or_default();
        if *count >= MAX_RUNS_PER_AUTOMATION {
            keep[index] = false;
        } else {
            *count += 1;
        }
    }
    let mut index = 0;
    runs.retain(|_| {
        let keep_run = keep[index];
        index += 1;
        keep_run
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::automations::model::{AutomationRunStatus, AutomationRunTrigger};

    fn test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "nsh-agent-ide-automations-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn run(id: u64, automation_id: AutomationId, status: AutomationRunStatus) -> AutomationRun {
        AutomationRun {
            id,
            automation_id,
            scheduled_for: id,
            trigger: AutomationRunTrigger::Scheduled,
            status,
            session_id: None,
            started_at: None,
            finished_at: None,
            error: None,
        }
    }

    #[test]
    fn round_trips_and_falls_back_to_default() {
        let dir = test_dir("roundtrip");
        assert_eq!(load_from(&dir), AutomationFile::default());

        let file = AutomationFile {
            schema_version: SCHEMA_VERSION,
            automations: vec![Automation {
                id: 7,
                name: "Nightly".into(),
                prompt: "check deps".into(),
                workspace_path: "/tmp/project".into(),
                provider: "claude".into(),
                model: None,
                effort: Some("high".into()),
                permission_mode: "ask".into(),
                cron: "0 9 * * *".into(),
                timezone: "UTC".into(),
                enabled: true,
                missed_run_grace_minutes: 30,
                next_run_at: 1_700_000_000_000,
                last_run_at: None,
                created_at: 1,
                updated_at: 2,
            }],
            runs: vec![run(1, 7, AutomationRunStatus::Succeeded)],
        };
        save_to(&dir, &file).unwrap();
        assert_eq!(load_from(&dir), file);

        std::fs::write(automations_file(&dir), "{not json").unwrap();
        assert_eq!(load_from(&dir), AutomationFile::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prunes_old_finished_runs_but_keeps_active() {
        let mut runs = Vec::new();
        for id in 1..=25 {
            runs.push(run(id, 1, AutomationRunStatus::Succeeded));
        }
        runs.push(run(26, 1, AutomationRunStatus::Running));
        runs.push(run(27, 2, AutomationRunStatus::Succeeded));
        prune_runs(&mut runs);
        let ones: Vec<&AutomationRun> =
            runs.iter().filter(|run| run.automation_id == 1).collect();
        assert_eq!(ones.len(), MAX_RUNS_PER_AUTOMATION + 1);
        assert!(ones.iter().any(|run| run.id == 26));
        assert!(ones.iter().any(|run| run.id == 6));
        assert!(!ones.iter().any(|run| run.id <= 5));
        assert!(runs.iter().any(|run| run.id == 27));
    }
}
