//! `state.json`: persists workspaces and their sessions (Claude Code session ids).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

mod model;
mod writer;

pub(super) use model::MODEL_CATALOG_SCHEMA_VERSION;
pub use model::*;
pub(crate) use writer::{PersistWriter, SAVE_DEBOUNCE};

/// Path to the state file inside the app data directory.
pub fn state_file(dir: &Path) -> PathBuf {
    dir.join(STATE_FILE)
}

/// Load state; returns the default when the file is missing or corrupt.
/// Corrupt files are moved aside to `state.json.corrupt` first so a later save
/// never silently overwrites them.
pub fn load_from(dir: &Path) -> PersistedState {
    let path = state_file(dir);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return PersistedState::default();
    };
    match serde_json::from_str(&text) {
        Ok(state) => state,
        Err(error) => {
            log::warn!("Failed to parse {}: {error}", path.display());
            if let Err(backup_error) = crate::link_state::backup_corrupt_file(&path) {
                log::warn!(
                    "Failed to back up corrupt {}: {backup_error}",
                    path.display()
                );
            }
            PersistedState::default()
        }
    }
}

/// Save compact state using a private, atomic replacement.
pub fn save_to(dir: &Path, state: &PersistedState) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(state)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    crate::private_file::write(&state_file(dir), &bytes)
}

/// Coalesce bursts of state mutations before writing.
use super::{Store, TitleSource};

impl Store {
    /// Mark state as dirty. The engine tick flushes after [`SAVE_DEBOUNCE`],
    /// so bursts collapse into one state build and one background write.
    pub(super) fn save_state(&self) {
        self.inner.with(|i| {
            if i.data_dir.is_none() {
                return;
            }
            i.save_pending = true;
            i.save_deadline = Some(Instant::now() + SAVE_DEBOUNCE);
        });
    }

    pub(crate) fn flush_pending_save_if_due(&self) {
        let due = self.inner.with(|i| {
            i.save_pending
                && i.save_deadline
                    .is_some_and(|deadline| Instant::now() >= deadline)
        });
        if due {
            self.flush_pending_save();
        }
    }

    pub(crate) fn flush_pending_save(&self) {
        let pending = self.inner.with(|i| {
            let pending = i.save_pending;
            i.save_pending = false;
            i.save_deadline = None;
            pending
        });
        if !pending {
            return;
        }
        let Some(state) = self.persisted_state() else {
            return;
        };
        self.inner.with(|i| {
            if let Some(writer) = i.persist.as_ref() {
                writer.submit(state);
            }
        });
    }

    /// Final synchronous-equivalent flush for daemon shutdown: builds once,
    /// submits to the writer and waits for it to hit disk.
    pub(crate) fn flush_pending_save_on_shutdown(&self) {
        let pending = self.inner.with(|i| {
            let pending = i.save_pending;
            i.save_pending = false;
            i.save_deadline = None;
            pending
        });
        if !pending {
            return;
        }
        let Some(state) = self.persisted_state() else {
            return;
        };
        self.inner.with(|i| {
            if let Some(writer) = i.persist.as_ref() {
                writer.submit(state);
                writer.flush();
            }
        });
    }

    fn persisted_state(&self) -> Option<PersistedState> {
        let dir = self.inner.with(|i| i.data_dir.clone());
        dir.as_ref()?;
        Some(self.inner.with(|i| {
            let workspaces = i.workspaces.with_untracked(|list| {
                list.iter()
                    .map(|workspace| {
                        let sessions =
                            workspace.sessions.with_untracked(|entries| {
                                entries
                                    .iter()
                                    .filter_map(|entry| {
                                        let effort = entry
                                            .model
                                            .effort
                                            .with_untracked(|state| state.selected.clone());
                                        let effort_by_model = entry
                                            .model
                                            .effort_by_model
                                            .with_untracked(|efforts| efforts.clone());
                                        entry.model.meta.with_untracked(|meta| {
                                            if meta.draft {
                                                return None;
                                            }
                                            meta.session_id.clone().map(|id| {
                                                let titled =
                                                    meta.title_source != TitleSource::Default;
                                                PersistedSession::new(meta.provider.as_str(), id)
                                                    .with_title(titled.then(|| meta.title.clone()))
                                                    .with_title_source(titled.then(|| {
                                                        meta.title_source.as_str().to_owned()
                                                    }))
                                                    .with_title_stage(titled.then(|| {
                                                        meta.title_stage.as_str().to_owned()
                                                    }))
                                                    .with_updated_at(meta.updated_at)
                                                    .with_model(meta.model.clone())
                                                    .with_effort(effort)
                                                    .with_effort_by_model(effort_by_model)
                                                    .with_permission_mode(Some(
                                                        meta.permission_mode.as_str().to_owned(),
                                                    ))
                                                    .with_context_usage(
                                                        meta.context_tokens,
                                                        meta.context_window,
                                                    )
                                                    .with_pinned(meta.pinned)
                                                    .with_archived(meta.archived)
                                                    .with_automation_id(meta.automation_id)
                                                    .with_bot_id(meta.bot_id)
                                                    .with_bot_home(meta.bot_home)
                                                    .with_preview(meta.last_message_preview.clone())
                                                    .with_model_log(meta.model_log.clone())
                                            })
                                        })
                                    })
                                    .collect()
                            });
                        PersistedWorkspace {
                            path: workspace.path.with_untracked(|p| p.to_string()),
                            bot_owner: workspace.bot_owner,
                            sessions,
                            icon: workspace.icon.with_untracked(|icon| icon.to_persisted()),
                            name: workspace
                                .name
                                .with_untracked(|name| name.as_ref().map(|name| name.to_string())),
                            collapsed: workspace.collapsed.with_untracked(|collapsed| *collapsed),
                            last_selection: workspace
                                .last_selection
                                .with_untracked(|selection| selection.clone()),
                        }
                    })
                    .collect()
            });
            let active_workspace = i.active_workspace.with_untracked(|v| *v);
            let disabled_agents = i.agents.with_untracked(|list| {
                list.iter()
                    .filter(|status| !status.enabled)
                    .map(|status| status.kind.as_str().to_owned())
                    .collect()
            });
            let default_agent = i
                .default_agent
                .with_untracked(|value| value.map(|kind| kind.as_str().to_owned()));
            let default_models = i.default_models.with_untracked(|models| {
                models
                    .iter()
                    .map(|(kind, model)| (kind.as_str().to_owned(), model.clone()))
                    .collect()
            });
            let default_permission_modes = i.default_permission_modes.with_untracked(|modes| {
                modes
                    .iter()
                    .map(|(kind, mode)| (kind.as_str().to_owned(), mode.as_str().to_owned()))
                    .collect()
            });
            let remember_last_used = Some(i.remember_last_used.with_untracked(|value| *value));
            let last_agent = i
                .last_agent
                .with_untracked(|value| value.map(|kind| kind.as_str().to_owned()));
            let last_models = i.last_models.with_untracked(|models| {
                models
                    .iter()
                    .map(|(kind, model)| (kind.as_str().to_owned(), model.clone()))
                    .collect()
            });
            let last_efforts = i.last_efforts.with_untracked(|efforts| {
                efforts
                    .iter()
                    .map(|(kind, effort)| (kind.as_str().to_owned(), effort.clone()))
                    .collect()
            });
            let last_permission_modes = i.last_permission_modes.with_untracked(|modes| {
                modes
                    .iter()
                    .map(|(kind, mode)| (kind.as_str().to_owned(), mode.as_str().to_owned()))
                    .collect()
            });
            let agent_launch = i.agent_launch.with_untracked(|configs| {
                configs
                    .iter()
                    .filter(|(_, config)| config.is_configured())
                    .map(|(kind, config)| {
                        (
                            kind.as_str().to_owned(),
                            PersistedAgentLaunch {
                                command: config.command.clone(),
                                arguments: config.arguments.clone(),
                                env: config.env.clone(),
                                effort: config.effort.clone(),
                            },
                        )
                    })
                    .collect()
            });
            let agent_model_catalogs = i.agent_models.with_untracked(|catalogs| {
                catalogs
                    .iter()
                    .filter(|(_, catalog)| catalog.loaded && !catalog.models.is_empty())
                    .map(|(kind, catalog)| {
                        (
                            kind.as_str().to_owned(),
                            PersistedModelCatalog {
                                schema_version: MODEL_CATALOG_SCHEMA_VERSION,
                                models: catalog.models.clone(),
                                efforts: catalog.efforts.clone(),
                                effort_config_id: catalog.effort_config_id.clone(),
                                effort_selected: catalog.effort_selected.clone(),
                                effort_allow_default: catalog.effort_allow_default,
                                model_efforts: catalog.model_efforts.clone(),
                                fetched_at: catalog.fetched_at.unwrap_or(0),
                                input_stamp: catalog.input_stamp.clone(),
                                cli_version: catalog.cli_version.clone(),
                            },
                        )
                    })
                    .collect()
            });
            let theme = Some(i.theme.with_untracked(|value| *value).as_str().to_owned());
            let language = Some(
                i.language
                    .with_untracked(|value| *value)
                    .as_str()
                    .to_owned(),
            );
            let auto_title_summary = Some(i.auto_title_summary.with_untracked(|value| *value));
            let follow_up_behavior = Some(
                i.follow_up_behavior
                    .with_untracked(|value| *value)
                    .as_str()
                    .to_owned(),
            );
            let prevent_sleep = Some(i.prevent_sleep.with_untracked(|value| *value));
            let lan_access = Some(i.lan_access.with_untracked(|value| *value));
            let http_proxy = Some(i.http_proxy.with_untracked(|value| value.clone()));
            let http_proxy_bypass = Some(i.http_proxy_bypass.with_untracked(|value| value.clone()));
            let quota_providers = i.quota_providers.with_untracked(|value| {
                value.as_ref().map(|providers| {
                    providers
                        .iter()
                        .map(|provider| provider.as_str().to_owned())
                        .collect()
                })
            });
            let sidebar_width = Some(i.sidebar_width.with_untracked(|value| *value));
            PersistedState {
                workspaces,
                active_workspace,
                disabled_agents,
                default_agent,
                default_models,
                default_permission_modes,
                remember_last_used,
                last_agent,
                last_models,
                last_efforts,
                last_permission_modes,
                agent_launch,
                agent_model_catalogs,
                theme,
                language,
                auto_title_summary,
                follow_up_behavior,
                prevent_sleep,
                lan_access,
                http_proxy,
                http_proxy_bypass,
                quota_providers,
                sidebar_width,
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::events::EffortOption;
    use std::collections::{BTreeMap, HashMap};

    #[test]
    fn background_writer_coalesces_bursts_and_surfaces_write_errors() {
        let dir = tempfile::tempdir().unwrap();
        let writer = PersistWriter::start(dir.path().to_path_buf());
        let mut last = PersistedState::default();
        for width in [1.0_f32, 2.0, 3.0] {
            last.sidebar_width = Some(width);
            writer.submit(last.clone());
        }
        writer.flush();
        assert_eq!(load_from(dir.path()).sidebar_width, Some(3.0));
        assert!((1..=3).contains(&writer.writes()));
        assert_eq!(writer.last_error(), None);

        // A broken destination must not stay silent: the error is recorded for snapshots.
        let broken = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(state_file(broken.path())).unwrap();
        let broken_writer = PersistWriter::start(broken.path().to_path_buf());
        broken_writer.submit(PersistedState::default());
        broken_writer.flush();
        assert!(
            broken_writer
                .last_error()
                .is_some_and(|error| !error.is_empty())
        );
    }

    #[test]
    fn round_trips_state() {
        let dir = crate::test_support::temp_dir("persist-test");
        let state = PersistedState {
            workspaces: vec![PersistedWorkspace {
                path: "/example/project".into(),
                bot_owner: None,
                sessions: vec![
                    PersistedSession::new("claude", "s1")
                        .with_title(Some("Chat".into()))
                        .with_title_source(Some("user".into()))
                        .with_title_stage(Some("refined".into()))
                        .with_updated_at(1234)
                        .with_model(Some(crate::agent::events::ModelInfo {
                            id: "sonnet".into(),
                            provider: None,
                            name: "Sonnet".into(),
                            resolved: Some("claude-sonnet-4-5".into()),
                            context_window: Some(200_000),
                            credit_multiplier: Some("0.30x".into()),
                            reasoning_efforts: Vec::new(),
                            default_effort: None,
                            is_default: false,
                        }))
                        .with_effort(Some("high".into()))
                        .with_effort_by_model(HashMap::from([
                            ("claude:sonnet".into(), Some("high".into())),
                            ("claude:haiku".into(), None),
                        ]))
                        .with_permission_mode(Some("full-access".into()))
                        .with_context_usage(Some(12_500), Some(200_000))
                        .with_preview(Some("Latest update".into())),
                    PersistedSession::new("pi", "s2"),
                ],
                icon: Some("builtin:rocket".into()),
                name: Some("Project".into()),
                collapsed: true,
                last_selection: Some(crate::state::SessionSelection {
                    provider: "codex".into(),
                    model: None,
                    effort: Some("high".into()),
                    permission_mode: Some("ask".into()),
                }),
            }],
            active_workspace: Some(0),
            disabled_agents: vec!["pi".into()],
            default_agent: Some("codex".into()),
            default_models: BTreeMap::from([(
                "codex".into(),
                crate::agent::events::ModelInfo {
                    id: "gpt-x".into(),
                    provider: None,
                    name: "GPT X".into(),
                    resolved: None,
                    context_window: Some(128_000),
                    credit_multiplier: None,
                    reasoning_efforts: Vec::new(),
                    default_effort: None,
                    is_default: false,
                },
            )]),
            default_permission_modes: BTreeMap::from([("codex".into(), "full-access".into())]),
            remember_last_used: Some(false),
            last_agent: Some("codex".into()),
            last_models: BTreeMap::from([(
                "codex".into(),
                crate::agent::events::ModelInfo {
                    id: "gpt-y".into(),
                    provider: None,
                    name: "GPT Y".into(),
                    resolved: None,
                    context_window: None,
                    credit_multiplier: None,
                    reasoning_efforts: Vec::new(),
                    default_effort: None,
                    is_default: false,
                },
            )]),
            last_efforts: BTreeMap::from([("codex".into(), "medium".into())]),
            last_permission_modes: BTreeMap::from([("codex".into(), "ask".into())]),
            agent_launch: BTreeMap::from([(
                "antigravity".into(),
                PersistedAgentLaunch {
                    command: "wrapper --profile work".into(),
                    arguments: "--model test".into(),
                    env: "GEMINI_API_KEY=test".into(),
                    effort: "high".into(),
                },
            )]),
            agent_model_catalogs: BTreeMap::from([(
                "antigravity".into(),
                PersistedModelCatalog {
                    schema_version: MODEL_CATALOG_SCHEMA_VERSION,
                    models: vec![crate::agent::events::ModelInfo {
                        id: "gemini-4-neon".into(),
                        provider: None,
                        name: "Gemini 4 Neon".into(),
                        resolved: None,
                        context_window: Some(1_000_000),
                        credit_multiplier: None,
                        reasoning_efforts: Vec::new(),
                        default_effort: None,
                        is_default: false,
                    }],
                    efforts: vec![EffortOption {
                        id: "high".into(),
                        label: "High".into(),
                    }],
                    effort_config_id: Some("thinking_level".into()),
                    effort_selected: Some("medium".into()),
                    effort_allow_default: false,
                    model_efforts: HashMap::from([(
                        "antigravity:gemini-4-neon".into(),
                        Some(vec![EffortOption {
                            id: "high".into(),
                            label: "High".into(),
                        }]),
                    )]),
                    fetched_at: 1_700_000_000_000,
                    input_stamp: Some("stamp".into()),
                    cli_version: Some("agy 1.4.3".into()),
                },
            )]),
            theme: Some("dark".into()),
            language: Some("zh".into()),
            auto_title_summary: Some(true),
            follow_up_behavior: Some("steer".into()),
            prevent_sleep: Some(true),
            lan_access: Some(true),
            http_proxy: Some("http://127.0.0.1:7890".into()),
            http_proxy_bypass: Some("*.internal".into()),
            quota_providers: Some(vec!["claude".into(), "codex".into()]),
            sidebar_width: Some(360.0),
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
        assert_eq!(
            state.workspaces[0].sessions[0].preview(),
            Some("Latest update")
        );
        assert!(legacy.disabled_agents.is_empty());
        assert_eq!(legacy.auto_title_summary, None);
        assert_eq!(legacy.follow_up_behavior, None);
        assert_eq!(legacy.prevent_sleep, None);
        assert_eq!(legacy.lan_access, None);
        assert_eq!(legacy.http_proxy, None);
        assert_eq!(legacy.http_proxy_bypass, None);
        assert_eq!(legacy.quota_providers, None);
        assert_eq!(legacy.workspaces[0].sessions[0].id(), "old-id");
        assert_eq!(legacy.workspaces[0].sessions[0].provider_name(), None);
        assert_eq!(legacy.workspaces[0].sessions[0].title(), None);
        assert_eq!(legacy.workspaces[0].sessions[0].title_source(), None);
        assert_eq!(legacy.workspaces[0].sessions[0].model(), None);
        assert_eq!(legacy.workspaces[0].sessions[0].effort(), None);
        assert!(
            legacy.workspaces[0].sessions[0]
                .effort_by_model()
                .is_empty()
        );
        assert_eq!(legacy.workspaces[0].sessions[0].permission_mode(), None);
        assert_eq!(legacy.workspaces[0].sessions[0].context_tokens(), None);
        assert_eq!(legacy.workspaces[0].sessions[0].context_window(), None);
        assert_eq!(legacy.default_agent, None);
        assert!(legacy.default_models.is_empty());
        assert!(legacy.default_permission_modes.is_empty());
        assert_eq!(legacy.remember_last_used, None);
        assert_eq!(legacy.last_agent, None);
        assert!(legacy.last_models.is_empty());
        assert!(legacy.last_efforts.is_empty());
        assert!(legacy.last_permission_modes.is_empty());
        assert_eq!(legacy.workspaces[0].last_selection, None);
        assert!(legacy.agent_launch.is_empty());
        assert!(legacy.agent_model_catalogs.is_empty());
        assert_eq!(legacy.sidebar_width, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_or_broken_file_is_default() {
        let dir = crate::test_support::temp_dir("persist-broken");
        assert_eq!(load_from(&dir), PersistedState::default());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(state_file(&dir), "{not json").unwrap();
        assert_eq!(load_from(&dir), PersistedState::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn saved_state_is_0600_even_over_preexisting_temp_and_compact() {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path()).unwrap();
        let temp = dir.path().join("state.json.tmp");
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o644)
            .open(&temp)
            .unwrap();
        std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o644)).unwrap();

        let state = PersistedState {
            language: Some("zh".into()),
            ..PersistedState::default()
        };
        save_to(dir.path(), &state).unwrap();
        let mode = std::fs::metadata(state_file(dir.path()))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "state.json must be private before rename");
        let text = std::fs::read_to_string(state_file(dir.path())).unwrap();
        assert!(!text.contains('\n'), "state.json should use compact JSON");
        assert_eq!(load_from(dir.path()), state);
    }

    #[test]
    fn corrupt_state_is_backed_up_before_default_return() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path()).unwrap();
        let corrupt = "{corrupt state json";
        std::fs::write(state_file(dir.path()), corrupt).unwrap();

        assert_eq!(load_from(dir.path()), PersistedState::default());
        let backup = dir.path().join("state.json.corrupt");
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), corrupt);

        // A later fresh save must succeed and never overwrite the corrupt backup.
        save_to(dir.path(), &PersistedState::default()).unwrap();
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), corrupt);
        assert_eq!(load_from(dir.path()), PersistedState::default());
    }
}
