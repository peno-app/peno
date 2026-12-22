//! Settings, preferences and agent configuration state.

use super::*;

/// How long a listed provider catalog is trusted before a background refresh.
const MODEL_CATALOG_TTL_MS: u64 = 6 * 60 * 60 * 1000;
/// Hold-off before re-probing a provider whose last probe listed nothing.
const MODEL_CATALOG_FAILURE_HOLD_MS: u64 = 30 * 1000;
/// Delay after launch overrides change before re-validating the cached catalog.
const CATALOG_REVALIDATE_DEBOUNCE_MS: u64 = 600;

/// Effort choices reported alongside a provider's model catalog.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct LiveEfforts {
    pub options: Vec<EffortOption>,
    pub config_id: Option<String>,
    pub selected: Option<String>,
    pub allow_default: bool,
}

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
        let mut launch_affecting = false;
        self.agent_launch_signal().update(|configs| {
            let previous = configs.get(&kind).cloned().unwrap_or_default();
            let mut config = previous.clone();
            update(&mut config);
            let affects_catalog = previous.command.trim() != config.command.trim()
                || previous.arguments.trim() != config.arguments.trim()
                || previous.env.trim() != config.env.trim();
            if config.is_configured() {
                if configs.get(&kind) != Some(&config) {
                    configs.insert(kind, config);
                    changed = true;
                    launch_affecting = affects_catalog;
                }
            } else if configs.remove(&kind).is_some() {
                changed = true;
                launch_affecting = affects_catalog;
            }
        });
        if changed {
            self.save_state();
            if launch_affecting {
                self.schedule_catalog_revalidation();
            }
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
    /// process; the result updates `agent_models_signal` and every session
    /// that has not listed its own catalog. Fresh cached catalogs are reused
    /// without spawning anything.
    pub fn ensure_agent_models_loaded(&self, kind: ProviderKind) {
        let launch = self.agent_launch_config(kind);
        let installed = self.agents_signal().with_untracked(|list| {
            list.iter()
                .any(|status| status.kind == kind && status.installed)
        });
        if !installed && !launch.has_command() {
            self.mark_catalog_unavailable(kind);
            return;
        }
        let base = self.catalog_input_base(kind);
        let version = self.agent_cli_version(kind);
        let now = super::helpers::now_unix_millis();
        let catalog = self.agent_model_catalog(kind);
        if catalog.loading {
            return;
        }
        if Self::catalog_is_fresh(&catalog, &base, version.as_deref(), now) {
            return;
        }
        if catalog
            .failed_at
            .is_some_and(|failed| now.saturating_sub(failed) < MODEL_CATALOG_FAILURE_HOLD_MS)
        {
            return;
        }
        self.agent_models_signal().update(|catalogs| {
            catalogs.entry(kind).or_default().loading = true;
        });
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
        for line in prov.catalog_initial_lines(
            &cwd,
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
                    let mut efforts: Option<LiveEfforts> = None;
                    let mut observed_model: Option<String> = None;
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
                            Ok(Some(RuntimeEvent::Agent(
                                AgentEvent::ReasoningEffortsListed {
                                    config_id,
                                    options,
                                    selected,
                                    allow_default,
                                },
                            ))) => {
                                efforts = Some(LiveEfforts {
                                    options,
                                    config_id,
                                    selected,
                                    allow_default,
                                });
                                if saw_models {
                                    break;
                                }
                            }
                            Ok(Some(RuntimeEvent::Agent(AgentEvent::SessionStarted {
                                model,
                                ..
                            }))) => {
                                if let Some(model) = model {
                                    observed_model = Some(model);
                                }
                                if saw_models {
                                    break;
                                }
                            }
                            Ok(Some(RuntimeEvent::Agent(AgentEvent::TurnFinished(_)))) => {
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
                    if !models.is_empty() && !models.iter().any(|model| model.is_default) {
                        if let Some(observed) = observed_model.as_deref() {
                            if let Some(target) = models.iter_mut().find(|model| {
                                model.id == observed
                                    || model.resolved.as_deref() == Some(observed)
                            }) {
                                target.is_default = true;
                            }
                        }
                    }
                    (models, efforts)
                });
                let (models, efforts) = task.await.unwrap_or_default();
                store.apply_catalog_probe(kind, models, efforts);
            });
        });
    }

    /// Launch/environment fingerprint a catalog listing belongs to; changed
    /// overrides, binary paths or CLI versions invalidate the cached listing.
    fn catalog_input_base(&self, kind: ProviderKind) -> String {
        let launch = self.agent_launch_config(kind);
        let detected = if launch.has_command() {
            String::new()
        } else {
            self.agents_signal().with_untracked(|list| {
                list.iter()
                    .find(|status| status.kind == kind)
                    .and_then(|status| status.path.clone())
                    .unwrap_or_default()
            })
        };
        format!(
            "{}|{}|{}|{}",
            detected,
            launch.command.trim(),
            launch.arguments.trim(),
            launch.env.trim()
        )
    }

    fn agent_cli_version(&self, kind: ProviderKind) -> Option<String> {
        self.agents_signal().with_untracked(|list| {
            list.iter()
                .find(|status| status.kind == kind)
                .and_then(|status| status.version.clone())
        })
    }

    fn catalog_is_fresh(
        catalog: &AgentModelCatalog,
        base: &str,
        version: Option<&str>,
        now: u64,
    ) -> bool {
        if !catalog.loaded {
            return false;
        }
        let Some(fetched_at) = catalog.fetched_at else {
            return false;
        };
        if now.saturating_sub(fetched_at) >= MODEL_CATALOG_TTL_MS {
            return false;
        }
        if catalog.input_stamp.as_deref() != Some(base) {
            return false;
        }
        if let (Some(stored), Some(current)) = (catalog.cli_version.as_deref(), version) {
            if stored != current {
                return false;
            }
        }
        true
    }

    /// Seed the session from the shared provider catalog (when available) and
    /// refresh that catalog in the background when missing or stale.
    pub(super) fn prefetch_session_catalog(&self, session_id: SessionId) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let kind = model.meta.get_untracked().provider;
        if !model.models_loaded.get_untracked() {
            self.seed_session_from_catalog(model, kind);
        }
        self.ensure_agent_models_loaded(kind);
    }

    /// Copy the shared provider catalog into a session that has not listed
    /// its own catalog yet. Returns whether session metadata changed.
    pub(super) fn seed_session_from_catalog(
        &self,
        model: SessionModel,
        kind: ProviderKind,
    ) -> bool {
        let catalog = self.agent_model_catalog(kind);
        let awaiting = self.inner.with(|i| {
            i.runtime
                .get(&model.id)
                .is_some_and(|rt| rt.awaiting_default_model)
        });
        if !catalog.loaded {
            if awaiting && model.meta.get_untracked().model.is_none() {
                if let Some(chosen) = self.default_model_for(kind) {
                    self.apply_session_model_choice(model, chosen);
                    self.clear_awaiting_default_model(model.id);
                    return true;
                }
            }
            return false;
        }
        let live = self.inner.with(|i| {
            i.runtime
                .get(&model.id)
                .is_some_and(|rt| rt.catalog_source == CatalogSource::Live)
        });
        if live {
            return false;
        }
        model.models.set(catalog.models.clone());
        model.models_loaded.set(true);
        self.inner.with(|i| {
            if let Some(rt) = i.runtime.get_mut(&model.id) {
                rt.catalog_source = CatalogSource::Shared;
            }
        });
        let mut changed = self.resolve_session_model(&model);
        if awaiting {
            if model.meta.get_untracked().model.is_none() {
                let preferred = self
                    .default_model_for(kind)
                    .map(|configured| {
                        catalog
                            .models
                            .iter()
                            .find(|option| configured.same_model(option))
                            .cloned()
                            .unwrap_or(configured)
                    })
                    .or_else(|| {
                        catalog
                            .models
                            .iter()
                            .find(|option| option.is_default)
                            .cloned()
                    });
                if let Some(chosen) = preferred {
                    self.apply_session_model_choice(model, chosen);
                    changed = true;
                }
            }
            self.clear_awaiting_default_model(model.id);
        }
        if !catalog.efforts.is_empty() {
            let existing = model.effort.with_untracked(|state| state.selected.clone());
            let selected = match existing {
                Some(current) if catalog.efforts.iter().any(|option| option.id == current) => {
                    Some(current)
                }
                _ => catalog.effort_selected.clone(),
            };
            model.effort.set(EffortState {
                options: catalog.efforts.clone(),
                selected,
                allow_default: catalog.effort_allow_default,
                config_id: catalog.effort_config_id.clone(),
            });
        }
        self.sync_effort_state(model);
        changed
    }

    fn apply_session_model_choice(&self, model: SessionModel, chosen: ModelInfo) {
        let chosen_window = chosen.context_window;
        model.meta.update(|m| {
            m.model = Some(chosen.clone());
            if let Some(window) = chosen_window {
                m.context_window = Some(window);
            }
        });
        self.inner.with(|i| {
            if let Some(rt) = i.runtime.get_mut(&model.id) {
                if !rt.model.meta.get_untracked().started {
                    rt.pending_model = Some(chosen.clone());
                }
            }
        });
        self.sync_effort_state(model);
    }

    fn clear_awaiting_default_model(&self, session_id: SessionId) {
        self.inner.with(|i| {
            if let Some(rt) = i.runtime.get_mut(&session_id) {
                rt.awaiting_default_model = false;
            }
        });
    }

    fn apply_catalog_to_sessions(&self, kind: ProviderKind) {
        let sessions: Vec<SessionModel> = self.inner.with(|i| {
            i.runtime
                .values()
                .filter(|rt| {
                    rt.model.meta.get_untracked().provider == kind
                        && rt.catalog_source != CatalogSource::Live
                })
                .map(|rt| rt.model)
                .collect()
        });
        let mut changed = false;
        for session in sessions {
            changed |= self.seed_session_from_catalog(session, kind);
        }
        if changed {
            self.save_state();
        }
    }

    fn mark_catalog_unavailable(&self, kind: ProviderKind) {
        let already = self.agent_models_signal().with_untracked(|catalogs| {
            catalogs.get(&kind).is_some_and(|entry| {
                entry.loaded
                    && !entry.loading
                    && entry.models.is_empty()
                    && entry.fetched_at.is_none()
                    && entry.input_stamp.is_none()
                    && entry.failed_at.is_none()
            })
        });
        if already {
            return;
        }
        self.agent_models_signal().update(|catalogs| {
            catalogs.insert(
                kind,
                AgentModelCatalog {
                    loaded: true,
                    ..Default::default()
                },
            );
        });
        self.apply_catalog_to_sessions(kind);
    }

    fn apply_catalog_probe(
        &self,
        kind: ProviderKind,
        models: Vec<ModelInfo>,
        efforts: Option<LiveEfforts>,
    ) {
        let now = super::helpers::now_unix_millis();
        let base = self.catalog_input_base(kind);
        let version = self.agent_cli_version(kind);
        self.agent_models_signal().update(|catalogs| {
            let entry = catalogs.entry(kind).or_default();
            entry.loading = false;
            if models.is_empty() {
                // Keep any older listing on display; back off before retrying.
                entry.loaded = true;
                entry.failed_at = Some(now);
                return;
            }
            entry.models = models;
            if let Some(efforts) = efforts {
                entry.efforts = efforts.options;
                entry.effort_config_id = efforts.config_id;
                entry.effort_selected = efforts.selected;
                entry.effort_allow_default = efforts.allow_default;
            }
            entry.loaded = true;
            entry.fetched_at = Some(now);
            entry.input_stamp = Some(base);
            entry.cli_version = version;
            entry.failed_at = None;
        });
        self.apply_catalog_to_sessions(kind);
        self.save_state();
    }

    /// A live session listed its provider's models: share them so new
    /// sessions and Settings open warm without probing again.
    pub(super) fn record_live_models(&self, kind: ProviderKind, models: Vec<ModelInfo>) {
        if models.is_empty() {
            return;
        }
        let base = self.catalog_input_base(kind);
        let version = self.agent_cli_version(kind);
        let now = super::helpers::now_unix_millis();
        self.agent_models_signal().update(|catalogs| {
            let entry = catalogs.entry(kind).or_default();
            entry.models = models;
            entry.loaded = true;
            entry.fetched_at = Some(now);
            entry.input_stamp = Some(base);
            entry.cli_version = version;
            entry.failed_at = None;
        });
        self.apply_catalog_to_sessions(kind);
        self.save_state();
    }

    /// A live session reported effort choices; cache non-empty menus so new
    /// sessions can show them before their own handshake completes.
    pub(super) fn record_live_efforts(&self, kind: ProviderKind, efforts: LiveEfforts) {
        if efforts.options.is_empty() {
            return;
        }
        self.agent_models_signal().update(|catalogs| {
            let entry = catalogs.entry(kind).or_default();
            entry.efforts = efforts.options;
            entry.effort_config_id = efforts.config_id;
            entry.effort_selected = efforts.selected;
            entry.effort_allow_default = efforts.allow_default;
        });
        self.apply_catalog_to_sessions(kind);
        self.save_state();
    }

    /// Refresh catalogs invalidated by new CLI versions, launch overrides or
    /// TTL expiry; a version observed after a listing fills the stamp without
    /// re-probing when the rest of the fingerprint matches.
    pub fn revalidate_agent_catalogs(&self) {
        let now = super::helpers::now_unix_millis();
        let kinds: Vec<ProviderKind> = self
            .agent_models_signal()
            .with_untracked(|catalogs| catalogs.keys().copied().collect());
        let mut version_backfilled = false;
        for kind in kinds {
            let version = self.agent_cli_version(kind);
            let base = self.catalog_input_base(kind);
            let mut fresh = false;
            self.agent_models_signal().update(|catalogs| {
                let Some(entry) = catalogs.get_mut(&kind) else {
                    return;
                };
                if entry.cli_version.is_none() && entry.input_stamp.as_deref() == Some(base.as_str())
                {
                    if let Some(version) = &version {
                        entry.cli_version = Some(version.clone());
                        version_backfilled = true;
                    }
                }
                fresh = Self::catalog_is_fresh(entry, &base, version.as_deref(), now);
            });
            if !fresh {
                self.ensure_agent_models_loaded(kind);
            }
        }
        if version_backfilled {
            self.save_state();
        }
    }

    fn schedule_catalog_revalidation(&self) {
        let store = *self;
        self.owner.run(|| {
            spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(
                    CATALOG_REVALIDATE_DEBOUNCE_MS,
                ))
                .await;
                store.revalidate_agent_catalogs();
            });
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
        // Clear failure holds so a rescan retries providers whose last probe failed.
        self.agent_models_signal().update(|catalogs| {
            for entry in catalogs.values_mut() {
                entry.failed_at = None;
            }
        });
        self.agents_signal().set(detect_agent_statuses(&disabled));
        self.normalize_default_agent();
        self.ensure_unstarted_sessions_available();
        self.save_state();
        self.probe_agent_versions();
        self.revalidate_agent_catalogs();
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
        self.revalidate_agent_catalogs();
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
