//! `state.json`: persists workspaces and their sessions (Claude Code session ids).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const STATE_FILE: &str = "state.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PersistedState {
    #[serde(default)]
    pub workspaces: Vec<PersistedWorkspace>,
    #[serde(default)]
    pub active_workspace: Option<usize>,
    /// Agent provider names disabled in Settings (e.g. `["pi"]`).
    #[serde(default)]
    pub disabled_agents: Vec<String>,
    /// Preferred agent provider for new sessions (e.g. `"pi"`).
    #[serde(default)]
    pub default_agent: Option<String>,
    /// Appearance preference: `"system"`, `"light"` or `"dark"`
    /// (`None`: follow the system).
    #[serde(default)]
    pub theme: Option<String>,
    /// Interface language: `"auto"`, `"en"` or `"zh"`
    /// (`None`: follow the system).
    #[serde(default)]
    pub language: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PersistedWorkspace {
    pub path: String,
    /// Saved sessions for this workspace, most recently opened first.
    #[serde(default)]
    pub sessions: Vec<PersistedSession>,
    /// Workspace icon: `"builtin:<id>"` or `"file:<path>"`; absent for the
    /// default folder icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Custom workspace name; absent when the folder name is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Whether the workspace's session list is collapsed.
    #[serde(default, skip_serializing_if = "is_false")]
    pub collapsed: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// One saved session. Old state files stored bare ids (Claude Code);
/// new entries also record which provider owns the session id.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum PersistedSession {
    Legacy(String),
    Detailed {
        provider: Option<String>,
        id: String,
        /// Custom session title; absent when the provider-derived title is used.
        #[serde(default)]
        title: Option<String>,
        /// Last activity time (Unix milliseconds); 0 when unknown.
        #[serde(default)]
        updated_at: u64,
    },
}

impl PersistedSession {
    pub fn new(provider: &str, id: impl Into<String>) -> Self {
        PersistedSession::Detailed {
            provider: Some(provider.to_owned()),
            id: id.into(),
            title: None,
            updated_at: 0,
        }
    }

    /// The title the user gave this session, if any.
    pub fn with_title(mut self, title: Option<String>) -> Self {
        if let PersistedSession::Detailed {
            title: current, ..
        } = &mut self
        {
            *current = title;
        }
        self
    }

    /// The custom title the user gave this session, if any.
    pub fn title(&self) -> Option<&str> {
        match self {
            PersistedSession::Legacy(_) => None,
            PersistedSession::Detailed { title, .. } => title.as_deref(),
        }
    }

    pub fn with_updated_at(mut self, updated_at: u64) -> Self {
        if let PersistedSession::Detailed {
            updated_at: current,
            ..
        } = &mut self
        {
            *current = updated_at;
        }
        self
    }

    pub fn updated_at(&self) -> u64 {
        match self {
            PersistedSession::Legacy(_) => 0,
            PersistedSession::Detailed { updated_at, .. } => *updated_at,
        }
    }

    pub fn id(&self) -> &str {
        match self {
            PersistedSession::Legacy(id) => id,
            PersistedSession::Detailed { id, .. } => id,
        }
    }

    pub fn provider_name(&self) -> Option<&str> {
        match self {
            PersistedSession::Legacy(_) => None,
            PersistedSession::Detailed { provider, .. } => provider.as_deref(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.id().is_empty()
    }
}

/// Path to the state file inside the app data directory.
pub fn state_file(dir: &Path) -> PathBuf {
    dir.join(STATE_FILE)
}

/// Load state; returns the default when the file is missing or corrupt.
pub fn load_from(dir: &Path) -> PersistedState {
    let Ok(text) = std::fs::read_to_string(state_file(dir)) else {
        return PersistedState::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

/// Save state (atomic replace: write a temp file, then rename).
pub fn save_to(dir: &Path, state: &PersistedState) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let text = serde_json::to_string_pretty(state)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    let target = state_file(dir);
    let temp = dir.join("state.json.tmp");
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, &target)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_state() {
        let dir = std::env::temp_dir().join(format!("nsh-agent-ide-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let state = PersistedState {
            workspaces: vec![PersistedWorkspace {
                path: "/example/project".into(),
                sessions: vec![
                    PersistedSession::new("claude", "s1")
                        .with_title(Some("Chat".into()))
                        .with_updated_at(1234),
                    PersistedSession::new("pi", "s2"),
                ],
                icon: Some("builtin:rocket".into()),
                name: Some("Project".into()),
                collapsed: true,
            }],
            active_workspace: Some(0),
            disabled_agents: vec!["pi".into()],
            default_agent: Some("codex".into()),
            theme: Some("dark".into()),
            language: Some("zh".into()),
        };
        save_to(&dir, &state).unwrap();
        assert_eq!(load_from(&dir), state);
        // Legacy state files (bare id strings) still load.
        std::fs::write(
            state_file(&dir),
            r#"{"workspaces":[{"path":"/p","sessions":["old-id"]}],"active_workspace":null}"#,
        )
        .unwrap();
        let legacy = load_from(&dir);
        assert_eq!(legacy.workspaces[0].sessions.len(), 1);
        assert!(legacy.disabled_agents.is_empty());
        assert_eq!(legacy.workspaces[0].sessions[0].id(), "old-id");
        assert_eq!(legacy.workspaces[0].sessions[0].provider_name(), None);
        assert_eq!(legacy.default_agent, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_or_broken_file_is_default() {
        let dir = std::env::temp_dir().join(format!("nsh-agent-ide-broken-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(load_from(&dir), PersistedState::default());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(state_file(&dir), "{not json").unwrap();
        assert_eq!(load_from(&dir), PersistedState::default());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
