//! Settings, preferences and agent configuration state.

use super::*;

impl Store {
    pub fn agents_signal(&self) -> Signal<Vec<AgentStatus>> {
        self.inner.with(|i| i.agents)
    }

    pub fn settings_open_signal(&self) -> Signal<bool> {
        self.inner.with(|i| i.settings_open)
    }

    pub fn default_agent_signal(&self) -> Signal<Option<ProviderKind>> {
        self.inner.with(|i| i.default_agent)
    }

    pub fn default_models_signal(&self) -> Signal<HashMap<ProviderKind, ModelInfo>> {
        self.inner.with(|i| i.default_models)
    }

    pub fn agent_launch_signal(&self) -> Signal<HashMap<ProviderKind, LaunchConfig>> {
        self.inner.with(|i| i.agent_launch)
    }

    /// Launch overrides for `kind`, read without tracking.
    pub fn agent_launch_config(&self, kind: ProviderKind) -> LaunchConfig {
        self.agent_launch_signal()
            .with_untracked(|configs| configs.get(&kind).cloned().unwrap_or_default())
    }

    pub fn set_agent_launch_command(&self, kind: ProviderKind, command: String) {
        self.update_agent_launch(kind, |config| config.command = command);
    }

    pub fn set_agent_launch_arguments(&self, kind: ProviderKind, arguments: String) {
        self.update_agent_launch(kind, |config| config.arguments = arguments);
    }

    pub fn set_agent_launch_env(&self, kind: ProviderKind, env: String) {
        self.update_agent_launch(kind, |config| config.env = env);
    }

    pub fn set_agent_launch_effort(&self, kind: ProviderKind, effort: String) {
        self.update_agent_launch(kind, |config| config.effort = effort);
    }

    /// Default thinking level configured for `kind`, if any.
    pub fn agent_default_effort(&self, kind: ProviderKind) -> Option<String> {
        let effort = self.agent_launch_config(kind).effort;
        let trimmed = effort.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }

    /// Effort options a provider/model exposes for settings. Providers with
    /// fixed options (Claude, Pi) report them directly; model-specific
    /// providers use the loaded catalog (Codex models, ACP effort config).
    pub fn agent_launch_effort_options(&self, kind: ProviderKind) -> Vec<crate::agent::events::EffortOption> {
        let provider_options = provider::provider(kind).default_effort_state().options;
        if !provider_options.is_empty() {
            return provider_options;
        }
        let catalog = self.agent_model_catalog(kind);
        if !catalog.efforts.is_empty() {
            return catalog.efforts;
        }
        if let Some(model) = self.default_model_for(kind) {
            if !model.reasoning_efforts.is_empty() {
                return model.reasoning_efforts;
            }
        }
        catalog
            .models
            .into_iter()
            .find(|model| !model.reasoning_efforts.is_empty())
            .map(|model| model.reasoning_efforts)
            .unwrap_or_default()
    }

    fn update_agent_launch(&self, kind: ProviderKind, update: impl FnOnce(&mut LaunchConfig)) {
        let mut changed = false;
        self.agent_launch_signal().update(|configs| {
            let mut config = configs.get(&kind).cloned().unwrap_or_default();
            update(&mut config);
            if config.is_configured() {
                if configs.get(&kind) != Some(&config) {
                    configs.insert(kind, config);
                    changed = true;
                }
            } else if configs.remove(&kind).is_some() {
                changed = true;
            }
        });
        if changed {
            self.save_state();
        }
    }

    pub fn agent_models_signal(&self) -> Signal<HashMap<ProviderKind, AgentModelCatalog>> {
        self.inner.with(|i| i.agent_models)
    }

    /// Default model chosen for `kind`, if any (reactive read).
    pub fn default_model_for(&self, kind: ProviderKind) -> Option<ModelInfo> {
        self.default_models_signal().get().get(&kind).cloned()
    }

    /// Reactive catalog for `kind` in the Settings panel.
    pub fn agent_model_catalog(&self, kind: ProviderKind) -> AgentModelCatalog {
        self.agent_models_signal()
            .get()
            .get(&kind)
            .cloned()
            .unwrap_or_default()
    }

    /// Set or clear the default model used by new sessions of `kind`.
    pub fn set_default_model(&self, kind: ProviderKind, model: Option<ModelInfo>) {
        let mut changed = false;
        self.default_models_signal().update(|models| match model {
            Some(model) if !model.id.is_empty() => {
                if models.get(&kind) != Some(&model) {
                    models.insert(kind, model);
                    changed = true;
                }
            }
            _ => {
                if models.remove(&kind).is_some() {
                    changed = true;
                }
            }
        });
        if changed {
            self.save_state();
        }
    }

    /// Load the model catalog for `kind` once, using a short-lived provider
    /// process; the result updates `agent_models_signal`.
    pub fn ensure_agent_models_loaded(&self, kind: ProviderKind) {
        let needed = self.agent_models_signal().with_untracked(|catalogs| {
            catalogs
                .get(&kind)
                .is_none_or(|entry| !entry.loaded && !entry.loading)
        });
        if !needed {
            return;
        }
        self.agent_models_signal().update(|catalogs| {
            let entry = catalogs.entry(kind).or_default();
            if !entry.loaded && !entry.loading {
                entry.loading = true;
            }
        });
        let launch = self.agent_launch_config(kind);
        let installed = self.agents_signal().with_untracked(|list| {
            list.iter()
                .any(|status| status.kind == kind && status.installed)
        });
        if !installed && !launch.has_command() {
            self.apply_agent_models(kind, Vec::new(), Vec::new());
            return;
        }
        let cwd = self
            .active_workspace()
            .map(|workspace| PathBuf::from(workspace.path.get_untracked().as_ref()))
            .filter(|path| path.is_dir())
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .filter(|path| path.is_dir())
            .unwrap_or_else(std::env::temp_dir);
        let prov = provider::provider(kind);
        let resolved = provider::resolve_launch(
            prov,
            &launch,
            detect::detected_path(kind).map(|path| path.to_string_lossy().into_owned()),
            None,
            None,
            prov.default_permission_mode(),
        );
        let adapter = prov.adapter_for(None, &launch);
        let (handle, mut events) = spawn_process(
            resolved.program,
            resolved.args,
            resolved.env,
            cwd.clone(),
            adapter,
        );
        for line in prov.initial_lines_for(
            &cwd,
            None,
            None,
            prov.default_permission_mode(),
            &launch,
        ) {
            handle.send_line(line);
        }
        if let Some(line) = prov.commands_request_line() {
            handle.send_line(line);
        }
        let request = prov.models_request_line();
        if !request.is_empty() {
            handle.send_line(request);
        }
        let store = *self;
        self.owner.run(|| {
            spawn(async move {
                let task = background(async move {
                    let deadline =
                        tokio::time::Instant::now() + std::time::Duration::from_secs(15);
                    let mut models = Vec::new();
                    let mut efforts = Vec::new();
                    let mut saw_models = false;
                    loop {
                        let remaining =
                            deadline.saturating_duration_since(tokio::time::Instant::now());
                        if remaining.is_zero() {
                            break;
                        }
                        match tokio::time::timeout(remaining, events.recv()).await {
                            Ok(Some(RuntimeEvent::Agent(AgentEvent::ProviderReady))) => {
                                if let Some(line) = prov.session_open_line(&cwd, None) {
                                    handle.send_line(line);
                                }
                            }
                            Ok(Some(RuntimeEvent::Agent(AgentEvent::ModelsListed {
                                models: listed,
                            }))) => {
                                models = listed;
                                if prov.reports_effort_with_models() {
                                    saw_models = true;
                                } else {
                                    break;
                                }
                            }
                            Ok(Some(RuntimeEvent::Agent(AgentEvent::ReasoningEffortsListed {
                                options,
                                ..
                            }))) => {
                                efforts = options;
                                if saw_models {
                                    break;
                                }
                            }
                            Ok(Some(RuntimeEvent::Agent(AgentEvent::SessionStarted { .. })))
                            | Ok(Some(RuntimeEvent::Agent(AgentEvent::TurnFinished(_)))) => {
                                if saw_models {
                                    break;
                                }
                            }
                            Ok(Some(RuntimeEvent::SpawnFailed(error))) => {
                                log::warn!(
                                    "Failed to load models for {}: {error}",
                                    kind.display_name()
                                );
                                break;
                            }
                            Ok(Some(RuntimeEvent::Exited(_))) | Ok(None) => break,
                            Ok(Some(_)) => {}
                            Err(_) => break,
                        }
                    }
                    drop(handle);
                    (models, efforts)
                });
                let (models, efforts) = task.await.unwrap_or_default();
                store.apply_agent_models(kind, models, efforts);
            });
        });
    }

    fn apply_agent_models(
        &self,
        kind: ProviderKind,
        models: Vec<ModelInfo>,
        efforts: Vec<crate::agent::events::EffortOption>,
    ) {
        self.agent_models_signal().update(|catalogs| {
            let entry = catalogs.entry(kind).or_default();
            entry.models = models;
            if !efforts.is_empty() {
                entry.efforts = efforts;
            }
            entry.loaded = true;
            entry.loading = false;
        });
    }

    pub fn theme_signal(&self) -> Signal<ThemePreference> {
        self.inner.with(|i| i.theme)
    }

    pub fn language_signal(&self) -> Signal<LanguagePreference> {
        self.inner.with(|i| i.language)
    }

    pub fn auto_title_summary_signal(&self) -> Signal<bool> {
        self.inner.with(|i| i.auto_title_summary)
    }

    /// Enable or disable the one-shot automatic title refinement (off by default).
    pub fn set_auto_title_summary(&self, enabled: bool) {
        if self.auto_title_summary_signal().with_untracked(|current| *current) == enabled {
            return;
        }
        self.auto_title_summary_signal().set(enabled);
        self.save_state();
    }

    pub fn sidebar_width_signal(&self) -> Signal<f32> {
        self.inner.with(|i| i.sidebar_width)
    }

    /// Set the sidebar width (clamped), persist it and save state.
    pub fn set_sidebar_width(&self, width: f32) {
        let width = clamp_sidebar_width(width);
        let signal = self.sidebar_width_signal();
        if signal.with_untracked(|current| (*current - width).abs() < 0.01) {
            return;
        }
        signal.set(width);
        self.save_state();
    }

    /// Set the interface language (Auto / English / Chinese), apply it and save it.
    pub fn set_language(&self, language: LanguagePreference) {
        if self.language_signal().with_untracked(|current| *current) == language {
            return;
        }
        self.language_signal().set(language);
        apply_language(language);
        self.save_state();
    }

    /// Set the app appearance (System / Light / Dark), apply it and save it.
    pub fn set_theme(&self, theme: ThemePreference) {
        if self.theme_signal().with_untracked(|current| *current) == theme {
            return;
        }
        self.theme_signal().set(theme);
        set_color_scheme(theme.appearance());
        self.save_state();
    }

    /// Effective default provider for new sessions, accounting for the saved
    /// preference only when that agent is currently selectable. Reads signals
    /// tracked so UI bindings update when the preference or availability changes.
    pub fn effective_default_agent(&self) -> ProviderKind {
        let available: Vec<ProviderKind> = self
            .agents_signal()
            .get()
            .into_iter()
            .filter(|status| self.is_status_selectable(status))
            .map(|status| status.kind)
            .collect();
        let preferred = self.default_agent_signal().get();
        resolve_default_agent(available, preferred)
    }

    /// Set the default provider for new sessions (must be currently selectable).
    pub fn set_default_agent(&self, kind: ProviderKind) {
        if !self.is_agent_available(kind) {
            return;
        }
        let current = self.default_agent_signal().with_untracked(|value| *value);
        if current == Some(kind) {
            return;
        }
        self.default_agent_signal().set(Some(kind));
        self.save_state();
    }

    pub fn settings_tab_signal(&self) -> Signal<SettingsTab> {
        self.inner.with(|i| i.settings_tab)
    }

    /// Select a tab in the Settings window.
    pub fn set_settings_tab(&self, tab: SettingsTab) {
        self.settings_tab_signal().set(tab);
    }

    pub fn open_settings(&self) {
        self.set_settings_tab(SettingsTab::General);
        self.settings_open_signal().set(true);
    }

    /// Open the Settings window on `tab`.
    pub fn open_settings_at(&self, tab: SettingsTab) {
        self.set_settings_tab(tab);
        self.settings_open_signal().set(true);
    }

    pub fn close_settings(&self) {
        self.settings_open_signal().set(false);
        // Reopening from the sidebar starts on General, as before the tab
        // moved into Store state; the menu selects its tab explicitly.
        self.settings_tab_signal().set(SettingsTab::General);
    }

    /// Reactive one-shot request to start renaming a session inline.
    pub fn session_rename_request_signal(&self) -> Signal<Option<SessionId>> {
        self.inner.with(|i| i.session_rename_request)
    }

    /// Ask the sidebar to start renaming the active session inline.
    pub fn request_rename_active_session(&self) {
        let Some(workspace) = self.active_workspace() else {
            return;
        };
        let Some(session) = self.active_session() else {
            return;
        };
        if workspace.collapsed.get_untracked() {
            self.set_workspace_collapsed(workspace.id, false);
        }
        self.session_rename_request_signal().set(Some(session.id));
    }

    /// Clear a pending inline-rename request once the row handled it.
    pub fn clear_session_rename_request(&self) {
        self.session_rename_request_signal().set(None);
    }

    /// Reactive one-shot request to focus the sidebar search input.
    pub fn sidebar_search_focus_request_signal(&self) -> Signal<bool> {
        self.inner.with(|i| i.sidebar_search_focus_request)
    }

    /// Ask the sidebar to focus its search input.
    pub fn request_sidebar_search_focus(&self) {
        self.sidebar_search_focus_request_signal().set(true);
    }

    /// Clear a pending search focus request once the sidebar handled it.
    pub fn clear_sidebar_search_focus_request(&self) {
        self.sidebar_search_focus_request_signal().set(false);
    }

    pub fn toggle_settings(&self) {
        let open = self
            .settings_open_signal()
            .with_untracked(|open| *open);
        if open {
            self.close_settings();
        } else {
            self.open_settings();
        }
    }

    /// Re-probe installed agent CLIs on this machine, keeping enabled choices.
    pub fn refresh_agents(&self) {
        let disabled = self.disabled_agent_names();
        self.agent_models_signal().set(HashMap::new());
        self.agents_signal().set(detect_agent_statuses(&disabled));
        self.normalize_default_agent();
        self.ensure_unstarted_sessions_available();
        self.save_state();
        self.probe_agent_versions();
    }

    /// Read each detected CLI's `--version` on a worker thread and update the
    /// agent list in place, so the Settings window can show version numbers.
    pub fn probe_agent_versions(&self) {
        let targets: Vec<(ProviderKind, PathBuf)> = self.agents_signal().with_untracked(|list| {
            list.iter()
                .filter(|status| status.installed)
                .filter_map(|status| {
                    status
                        .path
                        .as_ref()
                        .map(|path| (status.kind, PathBuf::from(path)))
                })
                .collect()
        });
        if targets.is_empty() {
            return;
        }
        let store = *self;
        self.owner.run(|| {
            spawn(async move {
                let handle = nsh_core::element::blocking(move || {
                    targets
                        .into_iter()
                        .map(|(kind, path)| (kind, detect::probe_version(&path)))
                        .collect::<Vec<_>>()
                });
                if let Ok(results) = handle.await {
                    store.apply_agent_versions(results);
                }
            });
        });
    }

    fn apply_agent_versions(&self, results: Vec<(ProviderKind, Option<String>)>) {
        let versions: HashMap<ProviderKind, Option<String>> = results.into_iter().collect();
        self.agents_signal().update(|list| {
            for status in list.iter_mut() {
                if let Some(version) = versions.get(&status.kind) {
                    status.version = version.clone();
                }
            }
        });
    }

    /// Enable or disable a provider. Disabled (or undetected) agents cannot be
    /// selected in the composer; unstarted sessions using one fall back to an
    /// available agent.
    pub fn set_agent_enabled(&self, kind: ProviderKind, enabled: bool) {
        let mut changed = false;
        self.agents_signal().update(|list| {
            for status in list.iter_mut() {
                if status.kind == kind && status.enabled != enabled {
                    status.enabled = enabled;
                    changed = true;
                }
            }
        });
        if !changed {
            return;
        }
        if !enabled {
            self.normalize_default_agent();
            self.switch_unstarted_sessions_from(kind);
        }
        self.save_state();
    }

    pub fn toggle_agent(&self, kind: ProviderKind) {
        let enabled = self.agents_signal().with_untracked(|list| {
            list.iter()
                .find(|status| status.kind == kind)
                .map(|status| status.enabled)
                .unwrap_or(false)
        });
        self.set_agent_enabled(kind, !enabled);
    }

    /// Detected or explicitly configured via a launch command override, and
    /// enabled by the user; selectable for new sessions.
    pub fn is_status_selectable(&self, status: &AgentStatus) -> bool {
        status.enabled
            && (status.installed
                || self
                    .agent_launch_signal()
                    .get()
                    .get(&status.kind)
                    .is_some_and(LaunchConfig::has_command))
    }

    /// Whether `kind` is detected or has a launch command override, and is enabled.
    pub fn is_agent_available(&self, kind: ProviderKind) -> bool {
        self.agents_signal().with_untracked(|list| {
            list.iter().any(|status| {
                status.kind == kind && self.is_status_selectable(status)
            })
        })
    }

    /// Providers currently selectable in the composer, in catalog order.
    pub fn selectable_agents(&self) -> Vec<ProviderKind> {
        self.agents_signal().with_untracked(|list| {
            list.iter()
                .filter(|status| self.is_status_selectable(status))
                .map(|status| status.kind)
                .collect()
        })
    }

    fn disabled_agent_names(&self) -> HashSet<String> {
        self.agents_signal().with_untracked(|list| {
            list.iter()
                .filter(|status| !status.enabled)
                .map(|status| status.kind.as_str().to_owned())
                .collect()
        })
    }

    /// Default provider for a new session: the saved preference when available,
    /// else Claude Code when available, else the first available provider, else
    /// Claude Code as a stable fallback.
    pub(super) fn default_new_provider(&self) -> ProviderKind {
        let available = self.selectable_agents();
        let preferred = self.default_agent_signal().with_untracked(|value| *value);
        resolve_default_agent(available, preferred)
    }

    /// Keep the saved default pointing at an available provider after an agent
    /// is disabled or disappears from detection.
    fn normalize_default_agent(&self) {
        let Some(stored) = self.default_agent_signal().with_untracked(|value| *value) else {
            return;
        };
        if self.is_agent_available(stored) {
            return;
        }
        let available = self.selectable_agents();
        let next = if available.contains(&DEFAULT_PROVIDER) {
            Some(DEFAULT_PROVIDER)
        } else {
            available.first().copied()
        };
        self.default_agent_signal().set(next);
    }

    /// Move unstarted sessions off a provider that was just disabled.
    fn switch_unstarted_sessions_from(&self, kind: ProviderKind) {
        let fallback = self
            .selectable_agents()
            .into_iter()
            .find(|available| *available != kind);
        let Some(fallback) = fallback else {
            return;
        };
        let ids: Vec<SessionId> = self.inner.with(|i| {
            i.runtime
                .iter()
                .filter_map(|(id, rt)| {
                    let meta = rt.model.meta.get_untracked();
                    (!meta.started && meta.provider == kind).then_some(*id)
                })
                .collect()
        });
        for id in ids {
            self.set_session_provider(id, fallback);
        }
    }

    /// After a re-probe, move unstarted sessions off agents that disappeared.
    fn ensure_unstarted_sessions_available(&self) {
        let ids: Vec<(SessionId, ProviderKind)> = self.inner.with(|i| {
            i.runtime
                .iter()
                .filter_map(|(id, rt)| {
                    let meta = rt.model.meta.get_untracked();
                    (!meta.started && !self.is_agent_available(meta.provider))
                        .then_some((*id, meta.provider))
                })
                .collect()
        });
        for (id, kind) in ids {
            let fallback = self
                .selectable_agents()
                .into_iter()
                .find(|available| *available != kind);
            if let Some(fallback) = fallback {
                self.set_session_provider(id, fallback);
            }
        }
    }
}

fn resolve_default_agent(
    available: Vec<ProviderKind>,
    preferred: Option<ProviderKind>,
) -> ProviderKind {
    if let Some(preferred) = preferred {
        if available.contains(&preferred) {
            return preferred;
        }
    }
    if available.contains(&DEFAULT_PROVIDER) {
        DEFAULT_PROVIDER
    } else {
        available.first().copied().unwrap_or(DEFAULT_PROVIDER)
    }
}

pub(super) fn detect_agent_statuses(disabled: &HashSet<String>) -> Vec<AgentStatus> {
    let paths = detect::search_paths();
    ALL_PROVIDERS
        .iter()
        .copied()
        .map(|kind| {
            let path = detect::resolve_program(&provider::provider(kind).program(), &paths);
            AgentStatus {
                kind,
                installed: path.is_some(),
                path: path.map(|path| path.to_string_lossy().into_owned()),
                enabled: !disabled.contains(kind.as_str()),
                version: None,
            }
        })
        .collect()
}
