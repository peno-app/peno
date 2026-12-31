//! Settings, preferences and launch configuration state.

mod agents;
mod catalog;
mod memory;

pub(super) use agents::detect_agent_statuses;
use agents::resolve_default_agent;
pub(super) use catalog::LiveEfforts;
pub(super) use memory::NewSessionSelection;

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

    pub fn default_permission_modes_signal(&self) -> Signal<HashMap<ProviderKind, PermissionMode>> {
        self.inner.with(|i| i.default_permission_modes)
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
        let trimmed = effort.trim().to_owned();
        let changed_last = self
            .last_efforts_signal()
            .with_untracked(|efforts| efforts.get(&kind).cloned())
            != (!trimmed.is_empty()).then_some(trimmed.clone());
        if changed_last {
            self.last_efforts_signal().update(|efforts| {
                if trimmed.is_empty() {
                    efforts.remove(&kind);
                } else {
                    efforts.insert(kind, trimmed.clone());
                }
            });
        }
        self.update_agent_launch(kind, |config| config.effort = effort);
        if changed_last {
            self.save_state();
        }
    }

    /// Default permission mode for new sessions of `kind`, falling back to
    /// the provider's own default when no supported preference is saved.
    pub fn default_permission_mode_for(&self, kind: ProviderKind) -> PermissionMode {
        let supported = provider::provider(kind).permission_modes();
        if let Some(mode) = self
            .default_permission_modes_signal()
            .get()
            .get(&kind)
            .copied()
            .filter(|mode| supported.contains(mode))
        {
            return mode;
        }
        let default = provider::provider(kind).default_permission_mode();
        if supported.contains(&default) {
            default
        } else {
            PermissionMode::Ask
        }
    }

    /// Save the preferred permission mode for new sessions of `kind`.
    pub fn set_default_permission_mode(&self, kind: ProviderKind, mode: PermissionMode) {
        if !provider::provider(kind).permission_modes().contains(&mode) {
            return;
        }
        let mut changed = false;
        self.default_permission_modes_signal().update(|modes| {
            if modes.get(&kind) != Some(&mode) {
                modes.insert(kind, mode);
                changed = true;
            }
        });
        if self
            .last_permission_modes_signal()
            .with_untracked(|modes| modes.get(&kind).copied())
            != Some(mode)
        {
            self.last_permission_modes_signal().update(|modes| {
                modes.insert(kind, mode);
            });
            changed = true;
        }
        if changed {
            self.save_state();
        }
    }

    /// Default thinking level configured for `kind`, if any.
    pub fn agent_default_effort(&self, kind: ProviderKind) -> Option<String> {
        let effort = self.agent_launch_config(kind).effort;
        let trimmed = effort.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }

    /// Effort options a provider model exposes. Model-specific providers use
    /// the selected model's reported efforts; ACP providers fall back to the
    /// catalog effort config, and fixed providers (Claude, Pi) use their
    /// default options when the model does not narrow them.
    pub fn agent_model_effort_options(
        &self,
        kind: ProviderKind,
        model: Option<&ModelInfo>,
    ) -> Vec<crate::agent::events::EffortOption> {
        if let Some(model) = model
            && !model.reasoning_efforts.is_empty()
        {
            return model.reasoning_efforts.clone();
        }
        if kind == ProviderKind::Codex {
            if let Some(model) = model {
                return model.reasoning_efforts.clone();
            }
            let catalog = self.agent_model_catalog(kind);
            let default_model = self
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
                        .find(|model| model.is_default)
                        .cloned()
                });
            return default_model
                .map(|model| model.reasoning_efforts)
                .or_else(|| {
                    catalog
                        .models
                        .into_iter()
                        .find(|model| !model.reasoning_efforts.is_empty())
                        .map(|model| model.reasoning_efforts)
                })
                .unwrap_or_default();
        }
        let provider_options = provider::provider(kind).default_effort_state().options;
        let catalog = self.agent_model_catalog(kind);
        if provider::provider(kind).effort_tracks_model_config() {
            if let Some(model) = model {
                if let Some(options) = catalog
                    .model_efforts
                    .get(&model.key())
                    .and_then(|entry| entry.as_ref())
                {
                    return options.clone();
                }
                if catalog
                    .models
                    .iter()
                    .any(|option| option.is_default && model.same_model(option))
                {
                    return catalog.efforts;
                }
                return Vec::new();
            }
            return catalog.efforts;
        }
        if !catalog.efforts.is_empty() && kind != ProviderKind::Claude {
            return catalog.efforts;
        }
        if !provider_options.is_empty() {
            return provider_options;
        }
        if !catalog.efforts.is_empty() {
            return catalog.efforts;
        }
        let default_model = self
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
                    .find(|model| model.is_default)
                    .cloned()
            });
        if let Some(model) = default_model
            && !model.reasoning_efforts.is_empty()
        {
            return model.reasoning_efforts;
        }
        catalog
            .models
            .into_iter()
            .find(|model| !model.reasoning_efforts.is_empty())
            .map(|model| model.reasoning_efforts)
            .unwrap_or_default()
    }

    /// Whether effort options for `kind`/`model` are known yet.
    pub fn agent_model_effort_options_known(
        &self,
        kind: ProviderKind,
        model: Option<&ModelInfo>,
    ) -> bool {
        if model.is_some_and(|model| !model.reasoning_efforts.is_empty()) {
            return true;
        }
        if kind == ProviderKind::Codex {
            return model.is_some()
                || self.default_model_for(kind).is_some()
                || self.agent_model_catalog(kind).loaded;
        }
        if matches!(kind, ProviderKind::Claude | ProviderKind::Pi) {
            return true;
        }
        let catalog = self.agent_model_catalog(kind);
        if provider::provider(kind).effort_tracks_model_config() {
            return match model {
                Some(model) => {
                    catalog
                        .model_efforts
                        .get(&model.key())
                        .is_some_and(|entry| entry.is_some())
                        || catalog
                            .models
                            .iter()
                            .any(|option| option.is_default && model.same_model(option))
                }
                None => catalog.loaded,
            };
        }
        if model.is_none() && self.default_model_for(kind).is_some() {
            return true;
        }
        catalog.loaded || !catalog.efforts.is_empty()
    }

    /// Effort options a provider exposes for its default launch.
    pub fn agent_launch_effort_options(
        &self,
        kind: ProviderKind,
    ) -> Vec<crate::agent::events::EffortOption> {
        let configured = self.default_model_for(kind);
        let catalog = self.agent_model_catalog(kind);
        let model = configured.map(|configured| {
            catalog
                .models
                .iter()
                .find(|option| configured.same_model(option))
                .cloned()
                .unwrap_or(configured)
        });
        self.agent_model_effort_options(kind, model.as_ref())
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
}

impl Store {
    pub fn theme_signal(&self) -> Signal<ThemePreference> {
        self.inner.with(|i| i.theme)
    }

    pub fn language_signal(&self) -> Signal<LanguagePreference> {
        self.inner.with(|i| i.language)
    }

    pub fn auto_title_summary_signal(&self) -> Signal<bool> {
        self.inner.with(|i| i.auto_title_summary)
    }

    pub fn follow_up_behavior_signal(&self) -> Signal<FollowUpBehavior> {
        self.inner.with(|i| i.follow_up_behavior)
    }

    /// Choose what submitting during a running turn does by default.
    pub fn set_follow_up_behavior(&self, behavior: FollowUpBehavior) {
        if self
            .follow_up_behavior_signal()
            .with_untracked(|current| *current)
            == behavior
        {
            return;
        }
        self.follow_up_behavior_signal().set(behavior);
        self.save_state();
    }

    /// Enable or disable the one-shot automatic title refinement (off by default).
    pub fn set_auto_title_summary(&self, enabled: bool) {
        if self
            .auto_title_summary_signal()
            .with_untracked(|current| *current)
            == enabled
        {
            return;
        }
        self.auto_title_summary_signal().set(enabled);
        self.save_state();
    }

    pub fn prevent_sleep_signal(&self) -> Signal<bool> {
        self.inner.with(|i| i.prevent_sleep)
    }

    /// Keep the host from idle sleep for remote control (off by default).
    pub fn set_prevent_sleep(&self, enabled: bool) {
        if self
            .prevent_sleep_signal()
            .with_untracked(|current| *current)
            == enabled
        {
            return;
        }
        self.prevent_sleep_signal().set(enabled);
        self.save_state();
    }

    pub fn lan_access_signal(&self) -> Signal<bool> {
        self.inner.with(|i| i.lan_access)
    }

    /// Listen for LAN direct phone connections (off by default).
    pub fn set_lan_access(&self, enabled: bool) {
        if self.lan_access_signal().with_untracked(|current| *current) == enabled {
            return;
        }
        self.lan_access_signal().set(enabled);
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
        crate::i18n::apply_language(language);
        if self.language_signal().with_untracked(|current| *current) == language {
            return;
        }
        self.language_signal().set(language);
        self.save_state();
    }

    /// Set the app appearance (System / Light / Dark), apply it and save it.
    pub fn set_theme(&self, theme: ThemePreference) {
        if self.theme_signal().with_untracked(|current| *current) == theme {
            return;
        }
        self.theme_signal().set(theme);
        self.save_state();
    }

    pub fn http_proxy_signal(&self) -> Signal<String> {
        self.inner.with(|i| i.http_proxy)
    }

    pub fn http_proxy_bypass_signal(&self) -> Signal<String> {
        self.inner.with(|i| i.http_proxy_bypass)
    }

    /// Explicit proxy applied to quota requests and spawned agent processes,
    /// or `None` when unset/unusable so inherited environment behavior stays.
    pub fn proxy_config(&self) -> Option<crate::proxy::ProxyConfig> {
        let url = self
            .http_proxy_signal()
            .with_untracked(|value| value.clone());
        let bypass = self
            .http_proxy_bypass_signal()
            .with_untracked(|value| value.clone());
        crate::proxy::ProxyConfig::from_settings(&url, &bypass)
    }

    /// Validate, persist and immediately apply an explicit HTTP proxy URL.
    /// Empty input clears the explicit proxy and keeps inherited env behavior.
    pub fn set_http_proxy(&self, value: &str) -> Result<(), String> {
        let normalized =
            crate::proxy::normalize_proxy_url(value).map_err(|error| error.message().to_owned())?;
        let signal = self.http_proxy_signal();
        if signal.with_untracked(|current| *current == normalized) {
            return Ok(());
        }
        signal.set(normalized);
        self.save_state();
        self.request_quota_refresh(None);
        Ok(())
    }

    /// Persist the optional bypass rules for the explicit HTTP proxy.
    pub fn set_http_proxy_bypass(&self, value: &str) {
        let normalized = crate::proxy::normalize_bypass_rules(value);
        let signal = self.http_proxy_bypass_signal();
        if signal.with_untracked(|current| *current == normalized) {
            return;
        }
        signal.set(normalized);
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
        self.last_agent_signal().set(Some(kind));
        self.save_state();
    }

    pub fn settings_tab_signal(&self) -> Signal<SettingsTab> {
        self.inner.with(|i| i.settings_tab)
    }

    /// Select a tab in the Settings window.
    pub fn set_settings_tab(&self, tab: SettingsTab) {
        self.settings_tab_signal().set_silent(tab);
    }

    pub fn open_settings(&self) {
        self.set_settings_tab(SettingsTab::General);
        self.settings_open_signal().set_silent(true);
    }

    /// Open the Settings window on `tab`.
    pub fn open_settings_at(&self, tab: SettingsTab) {
        self.set_settings_tab(tab);
        self.settings_open_signal().set_silent(true);
    }

    pub fn close_settings(&self) {
        self.settings_open_signal().set_silent(false);
        // Reopening from the sidebar starts on General, as before the tab
        // moved into Store state; the menu selects its tab explicitly.
        self.settings_tab_signal().set_silent(SettingsTab::General);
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
        self.session_rename_request_signal()
            .set_silent(Some(session.id));
    }

    /// Clear a pending inline-rename request once the row handled it.
    pub fn clear_session_rename_request(&self) {
        self.session_rename_request_signal().set_silent(None);
    }

    /// Reactive one-shot request to focus the sidebar search input.
    pub fn sidebar_search_focus_request_signal(&self) -> Signal<bool> {
        self.inner.with(|i| i.sidebar_search_focus_request)
    }

    /// Ask the sidebar to focus its search input.
    pub fn request_sidebar_search_focus(&self) {
        self.sidebar_search_focus_request_signal().set_silent(true);
    }

    /// Clear a pending search focus request once the sidebar handled it.
    pub fn clear_sidebar_search_focus_request(&self) {
        self.sidebar_search_focus_request_signal().set_silent(false);
    }

    pub fn toggle_settings(&self) {
        let open = self.settings_open_signal().with_untracked(|open| *open);
        if open {
            self.close_settings();
        } else {
            self.open_settings();
        }
    }
}
