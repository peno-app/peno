//! Remembered agent/model selection for new sessions.
//!
//! New sessions can reuse the choice made last time in the same workspace, or
//! the last global choice, before falling back to the explicit defaults.
//! Turning `remember_last_used` off restores the explicit-defaults behavior.

use super::super::*;

/// The resolved starting selection for a new session.
#[derive(Debug, Clone)]
pub(in crate::state) struct NewSessionSelection {
    pub kind: ProviderKind,
    pub model: Option<ModelInfo>,
    pub effort: Option<String>,
    pub permission_mode: Option<PermissionMode>,
}

impl Store {
    pub fn remember_last_used_signal(&self) -> Signal<bool> {
        self.inner.with(|i| i.remember_last_used)
    }

    pub fn last_agent_signal(&self) -> Signal<Option<ProviderKind>> {
        self.inner.with(|i| i.last_agent)
    }

    pub fn last_models_signal(&self) -> Signal<HashMap<ProviderKind, ModelInfo>> {
        self.inner.with(|i| i.last_models)
    }

    pub fn last_efforts_signal(&self) -> Signal<HashMap<ProviderKind, String>> {
        self.inner.with(|i| i.last_efforts)
    }

    pub fn last_permission_modes_signal(&self) -> Signal<HashMap<ProviderKind, PermissionMode>> {
        self.inner.with(|i| i.last_permission_modes)
    }

    /// Whether new sessions reuse the last selection (on by default).
    pub fn set_remember_last_used(&self, enabled: bool) {
        if self
            .remember_last_used_signal()
            .with_untracked(|current| *current)
            == enabled
        {
            return;
        }
        self.remember_last_used_signal().set(enabled);
        self.save_state();
    }

    /// Forget the remembered selection of one workspace.
    pub fn clear_workspace_selection(&self, workspace: WorkspaceId) {
        let Some(workspace) = self.workspace_by_id(workspace) else {
            return;
        };
        if workspace
            .last_selection
            .with_untracked(|selection| selection.is_some())
        {
            workspace.last_selection.set(None);
            self.save_state();
        }
    }

    fn validated_model(&self, kind: ProviderKind, model: Option<ModelInfo>) -> Option<ModelInfo> {
        let model = model.filter(|model| !model.id.is_empty())?;
        let catalog = self.agent_model_catalog(kind);
        if catalog.loaded && !catalog.models.is_empty() {
            catalog
                .models
                .iter()
                .find(|option| model.same_model(option))
                .cloned()
        } else {
            Some(model)
        }
    }

    fn selection_for_kind(
        &self,
        kind: ProviderKind,
        saved: Option<&SessionSelection>,
        use_last: bool,
    ) -> NewSessionSelection {
        let saved = saved.filter(|saved| saved.provider == kind.as_str());
        let model = saved
            .and_then(|saved| saved.model.clone())
            .or_else(|| {
                use_last
                    .then(|| {
                        self.last_models_signal()
                            .with_untracked(|models| models.get(&kind).cloned())
                    })
                    .flatten()
            })
            .or_else(|| self.default_model_for(kind));
        let model = self
            .validated_model(kind, model)
            .or_else(|| self.validated_model(kind, self.default_model_for(kind)));
        let effort = saved
            .and_then(|saved| saved.effort.clone())
            .or_else(|| {
                use_last
                    .then(|| {
                        self.last_efforts_signal()
                            .with_untracked(|efforts| efforts.get(&kind).cloned())
                    })
                    .flatten()
            })
            .or_else(|| self.agent_default_effort(kind));
        let permission_mode = saved
            .and_then(|saved| saved.permission_mode.as_deref())
            .and_then(PermissionMode::from_name)
            .or_else(|| {
                use_last
                    .then(|| {
                        self.last_permission_modes_signal()
                            .with_untracked(|modes| modes.get(&kind).copied())
                    })
                    .flatten()
            })
            .unwrap_or_else(|| self.default_permission_mode_for(kind));
        NewSessionSelection {
            kind,
            model,
            effort,
            permission_mode: Some(permission_mode),
        }
    }

    /// Resolve the starting selection for a new session in `workspace`.
    pub(in crate::state) fn new_session_selection(
        &self,
        workspace: Option<WorkspaceModel>,
    ) -> NewSessionSelection {
        let remember = self
            .remember_last_used_signal()
            .with_untracked(|value| *value);
        if remember {
            if let Some(workspace) = workspace.filter(|workspace| workspace.bot_owner.is_none())
                && let Some(saved) = workspace
                    .last_selection
                    .with_untracked(|selection| selection.clone())
                && let Some(kind) = ProviderKind::from_name(&saved.provider)
                && self.is_agent_available(kind)
            {
                return self.selection_for_kind(kind, Some(&saved), true);
            }
            if let Some(kind) = self.last_agent_signal().with_untracked(|value| *value)
                && self.is_agent_available(kind)
            {
                return self.selection_for_kind(kind, None, true);
            }
        }
        let kind = self.default_new_provider();
        self.selection_for_kind(kind, None, false)
    }

    /// Resolve the starting selection for a new session forced onto `kind`.
    pub(in crate::state) fn new_session_selection_for_agent(
        &self,
        workspace: Option<WorkspaceModel>,
        kind: ProviderKind,
    ) -> NewSessionSelection {
        let remember = self
            .remember_last_used_signal()
            .with_untracked(|value| *value);
        let saved = remember
            .then(|| {
                workspace.and_then(|workspace| {
                    workspace
                        .last_selection
                        .with_untracked(|selection| selection.clone())
                })
            })
            .flatten();
        self.selection_for_kind(kind, saved.as_ref(), remember)
    }

    fn workspace_for_session(&self, session_id: SessionId) -> Option<WorkspaceModel> {
        self.workspaces_signal().with_untracked(|list| {
            list.iter().copied().find(|workspace| {
                workspace
                    .sessions
                    .with_untracked(|sessions| sessions.iter().any(|entry| entry.id == session_id))
            })
        })
    }

    /// Record a user-chosen session selection as the last used choice, both
    /// globally and for the session's workspace.
    pub(in crate::state) fn record_session_selection(&self, session_id: SessionId) {
        let Some(session) = self.session_model(session_id) else {
            return;
        };
        let Some(workspace) = self.workspace_for_session(session_id) else {
            return;
        };
        if workspace.bot_owner.is_some() {
            return;
        }
        let meta = session.meta.get_untracked();
        if meta.bot_id.is_some() || meta.automation_id.is_some() {
            return;
        }
        let kind = meta.provider;
        let model = meta.model.clone();
        let effort = session.effort.get_untracked().selected;
        let permission = meta.permission_mode;
        let mut changed = false;
        if self.last_agent_signal().with_untracked(|value| *value) != Some(kind) {
            self.last_agent_signal().set(Some(kind));
            changed = true;
        }
        if let Some(model) = model.clone() {
            let previous = self
                .last_models_signal()
                .with_untracked(|models| models.get(&kind).cloned());
            if previous.as_ref() != Some(&model) {
                self.last_models_signal().update(|models| {
                    models.insert(kind, model.clone());
                });
                changed = true;
            }
        }
        let previous_effort = self
            .last_efforts_signal()
            .with_untracked(|efforts| efforts.get(&kind).cloned());
        if previous_effort != effort {
            self.last_efforts_signal().update(|efforts| match &effort {
                Some(effort) => {
                    efforts.insert(kind, effort.clone());
                }
                None => {
                    efforts.remove(&kind);
                }
            });
            changed = true;
        }
        let previous_permission = self
            .last_permission_modes_signal()
            .with_untracked(|modes| modes.get(&kind).copied());
        if previous_permission != Some(permission) {
            self.last_permission_modes_signal().update(|modes| {
                modes.insert(kind, permission);
            });
            changed = true;
        }
        let effective_model = model
            .or_else(|| {
                self.last_models_signal()
                    .with_untracked(|models| models.get(&kind).cloned())
            })
            .or_else(|| self.default_model_for(kind));
        let selection = SessionSelection {
            provider: kind.as_str().to_owned(),
            model: effective_model,
            effort: effort.clone(),
            permission_mode: Some(permission.as_str().to_owned()),
        };
        let previous_selection = workspace
            .last_selection
            .with_untracked(|current| current.clone());
        if previous_selection.as_ref() != Some(&selection) {
            workspace.last_selection.set(Some(selection));
            changed = true;
        }
        if changed {
            self.save_state();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn model(id: &str) -> ModelInfo {
        ModelInfo {
            id: id.into(),
            provider: None,
            name: id.into(),
            resolved: None,
            context_window: None,
            credit_multiplier: None,
            reasoning_efforts: Vec::new(),
            default_effort: None,
            is_default: false,
        }
    }

    fn fixture(name: &str) -> String {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures")
            .join(name)
            .to_string_lossy()
            .into_owned()
    }

    fn setup_store() -> Store {
        crate::compat::set_data_dir(None);
        let store = Store::new();
        store.agent_launch_signal().update(|map| {
            for (kind, script) in [
                (ProviderKind::Claude, "fake-claude.py"),
                (ProviderKind::Pi, "fake-pi.py"),
                (ProviderKind::Codex, "fake-codex.py"),
            ] {
                map.insert(
                    kind,
                    LaunchConfig {
                        command: fixture(script),
                        arguments: String::new(),
                        env: String::new(),
                        effort: String::new(),
                    },
                );
            }
        });
        store
    }

    fn run_local(test: impl std::future::Future<Output = ()>) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        tokio::task::LocalSet::new().block_on(&runtime, test);
    }

    #[test]
    fn remembers_selection_per_workspace_and_globally() {
        run_local(async {
            let store = setup_store();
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

            // First session starts on the default provider with no memory yet.
            let selection = store.new_session_selection(Some(ws_a));
            assert_eq!(selection.kind, ProviderKind::Claude);
            let entry = store.new_session_in(ws_a, selection);
            assert_eq!(
                entry.model.meta.get_untracked().provider,
                ProviderKind::Claude
            );
            assert!(ws_a.last_selection.with_untracked(Option::is_none));

            // Choosing a model in the workspace is remembered there and globally.
            store.set_session_model(entry.id, model("haiku"));
            let saved = ws_a
                .last_selection
                .with_untracked(|selection| selection.clone())
                .expect("workspace remembers the choice");
            assert_eq!(saved.provider, "claude");
            assert_eq!(
                saved.model.as_ref().map(|model| model.id.as_str()),
                Some("haiku")
            );

            let next = store.new_session_selection(Some(ws_a));
            assert_eq!(next.kind, ProviderKind::Claude);
            assert_eq!(
                next.model.as_ref().map(|model| model.id.as_str()),
                Some("haiku")
            );

            // Another workspace inherits the global last choice, not A's workspace slot.
            let other = store.new_session_selection(Some(ws_b));
            assert_eq!(other.kind, ProviderKind::Claude);
            assert_eq!(
                other.model.as_ref().map(|model| model.id.as_str()),
                Some("haiku")
            );

            // Switching provider updates the workspace memory and the global last agent.
            let draft_b = store.new_session_in(ws_b, other);
            store.set_session_provider(draft_b.id, ProviderKind::Pi);
            let ws_b_saved = ws_b
                .last_selection
                .with_untracked(|selection| selection.clone())
                .expect("workspace B remembers Pi");
            assert_eq!(ws_b_saved.provider, "pi");
            assert_eq!(
                store.new_session_selection(Some(ws_b)).kind,
                ProviderKind::Pi
            );
            // A keeps its own workspace choice; clearing it falls back to the global last.
            assert_eq!(
                store.new_session_selection(Some(ws_a)).kind,
                ProviderKind::Claude
            );
            store.clear_workspace_selection(ws_a.id);
            assert!(ws_a.last_selection.with_untracked(Option::is_none));
            assert_eq!(
                store.new_session_selection(Some(ws_a)).kind,
                ProviderKind::Pi
            );

            // Turning the toggle off restores the explicit-defaults behavior.
            store.set_remember_last_used(false);
            let fixed = store.new_session_selection(Some(ws_b));
            assert_eq!(fixed.kind, ProviderKind::Claude);
            assert_eq!(fixed.model, None);
            store.set_remember_last_used(true);
            assert_eq!(
                store.new_session_selection(Some(ws_b)).kind,
                ProviderKind::Pi
            );
        });
    }

    #[test]
    fn unavailable_remembered_model_falls_back_to_default() {
        run_local(async {
            let store = setup_store();
            let dir = tempfile::tempdir().unwrap();
            store.push_workspace(
                dir.path().to_path_buf(),
                Vec::new(),
                false,
                WorkspaceIcon::None,
                None,
                false,
                None,
                Some(SessionSelection {
                    provider: "claude".into(),
                    model: Some(model("removed-model")),
                    effort: None,
                    permission_mode: None,
                }),
            );
            let workspace = store.workspaces_signal().get_untracked()[0];
            store.set_default_model(ProviderKind::Claude, Some(model("haiku")));
            let catalog = AgentModelCatalog {
                models: vec![model("haiku"), model("sonnet")],
                loaded: true,
                ..AgentModelCatalog::default()
            };
            store.agent_models_signal().update(|catalogs| {
                catalogs.insert(ProviderKind::Claude, catalog);
            });
            let selection = store.new_session_selection(Some(workspace));
            assert_eq!(selection.kind, ProviderKind::Claude);
            assert_eq!(
                selection.model.as_ref().map(|model| model.id.as_str()),
                Some("haiku")
            );
        });
    }
}
