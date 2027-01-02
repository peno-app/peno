use super::*;

impl Store {
    pub fn agents_signal(&self) -> Signal<Vec<AgentStatus>> {
        self.inner.with(|inner| inner.agents)
    }

    pub fn settings_open_signal(&self) -> Signal<bool> {
        self.inner.with(|inner| inner.settings_open)
    }

    pub fn default_agent_signal(&self) -> Signal<Option<ProviderKind>> {
        self.inner.with(|inner| inner.default_agent)
    }

    pub fn default_models_signal(&self) -> Signal<HashMap<ProviderKind, ModelInfo>> {
        self.inner.with(|inner| inner.default_models)
    }

    pub fn default_permission_modes_signal(&self) -> Signal<HashMap<ProviderKind, PermissionMode>> {
        self.inner.with(|inner| inner.default_permission_modes)
    }

    /// Default permission mode for new sessions of `kind`, falling back to
    /// the provider's own default when no supported preference is saved.
    pub fn default_permission_mode_for(&self, kind: ProviderKind) -> PermissionMode {
        let supported = peno_daemon_api::provider::permission_modes(kind);
        if let Some(mode) = self
            .default_permission_modes_signal()
            .get()
            .get(&kind)
            .copied()
            .filter(|mode| supported.contains(mode))
        {
            return mode;
        }
        let default = peno_daemon_api::provider::default_permission_mode(kind);
        if supported.contains(&default) {
            default
        } else {
            PermissionMode::Ask
        }
    }

    pub fn set_default_permission_mode(&self, kind: ProviderKind, mode: PermissionMode) {
        self.call_or_log(
            "set_default_permission_mode",
            json!({ "provider": kind, "mode": mode.as_str() }),
        );
    }

    pub fn agent_launch_signal(&self) -> Signal<HashMap<ProviderKind, LaunchConfig>> {
        self.inner.with(|inner| inner.agent_launch)
    }

    pub fn agent_launch_config(&self, kind: ProviderKind) -> LaunchConfig {
        self.agent_launch_signal()
            .get()
            .get(&kind)
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_agent_launch_command(&self, kind: ProviderKind, command: String) {
        self.call_or_log(
            "set_agent_launch_command",
            json!({ "provider": kind, "value": command }),
        );
    }

    pub fn set_agent_launch_arguments(&self, kind: ProviderKind, arguments: String) {
        self.call_or_log(
            "set_agent_launch_arguments",
            json!({ "provider": kind, "value": arguments }),
        );
    }

    pub fn set_agent_launch_env(&self, kind: ProviderKind, env: String) {
        self.call_or_log(
            "set_agent_launch_env",
            json!({ "provider": kind, "value": env }),
        );
    }

    pub fn set_agent_launch_effort(&self, kind: ProviderKind, effort: String) {
        self.call_or_log(
            "set_agent_launch_effort",
            json!({ "provider": kind, "value": effort }),
        );
    }

    pub fn agent_default_effort(&self, kind: ProviderKind) -> Option<String> {
        let effort = self.agent_launch_config(kind).effort;
        let trimmed = effort.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }

    pub fn agent_model_effort_options(
        &self,
        kind: ProviderKind,
        model: Option<&ModelInfo>,
    ) -> Vec<EffortOption> {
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
        let provider_options = peno_daemon_api::provider::default_effort_state(kind).options;
        let catalog = self.agent_model_catalog(kind);
        if peno_daemon_api::provider::effort_tracks_model_config(kind) {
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
        if peno_daemon_api::provider::effort_tracks_model_config(kind) {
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

    pub fn agent_launch_effort_options(&self, kind: ProviderKind) -> Vec<EffortOption> {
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

    pub fn agent_models_signal(&self) -> Signal<HashMap<ProviderKind, AgentModelCatalog>> {
        self.inner.with(|inner| inner.agent_models)
    }

    pub fn default_model_for(&self, kind: ProviderKind) -> Option<ModelInfo> {
        self.default_models_signal().get().get(&kind).cloned()
    }

    pub fn agent_model_catalog(&self, kind: ProviderKind) -> AgentModelCatalog {
        self.agent_models_signal()
            .get()
            .get(&kind)
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_default_model(&self, kind: ProviderKind, model: Option<ModelInfo>) {
        self.call_or_log(
            "set_default_model",
            json!({ "provider": kind, "model": model }),
        );
    }

    pub fn theme_signal(&self) -> Signal<ThemePreference> {
        self.inner.with(|inner| inner.theme)
    }

    pub fn language_signal(&self) -> Signal<LanguagePreference> {
        self.inner.with(|inner| inner.language)
    }

    pub fn auto_title_summary_signal(&self) -> Signal<bool> {
        self.inner.with(|inner| inner.auto_title_summary)
    }

    pub fn prevent_sleep_signal(&self) -> Signal<bool> {
        self.inner.with(|inner| inner.prevent_sleep)
    }

    pub fn lan_access_signal(&self) -> Signal<bool> {
        self.inner.with(|inner| inner.lan_access)
    }

    pub fn http_proxy_signal(&self) -> Signal<String> {
        self.inner.with(|inner| inner.http_proxy)
    }

    pub fn http_proxy_bypass_signal(&self) -> Signal<String> {
        self.inner.with(|inner| inner.http_proxy_bypass)
    }

    pub fn sidebar_width_signal(&self) -> Signal<f32> {
        self.inner.with(|inner| inner.sidebar_width)
    }

    pub fn set_auto_title_summary(&self, enabled: bool) {
        self.call_or_log("set_auto_title_summary", json!({ "enabled": enabled }));
    }

    pub fn set_prevent_sleep(&self, enabled: bool) {
        self.call_or_log("set_prevent_sleep", json!({ "enabled": enabled }));
    }

    pub fn set_lan_access(&self, enabled: bool) {
        self.call_or_log("set_lan_access", json!({ "enabled": enabled }));
    }

    pub fn set_http_proxy(&self, value: String) {
        self.call_or_log("set_http_proxy", json!({ "value": value }));
    }

    pub fn set_http_proxy_bypass(&self, value: String) {
        self.call_or_log("set_http_proxy_bypass", json!({ "value": value }));
    }

    pub fn set_sidebar_width(&self, width: f32) {
        let width = clamp_sidebar_width(width);
        self.sidebar_width_signal().set(width);
        crate::state::ui_prefs::save_sidebar_width(width);
        self.call_or_log("set_sidebar_width", json!({ "width": width }));
    }

    pub fn voice_language_signal(&self) -> Signal<peno_chat_presentation::speech::SpeechLanguage> {
        self.inner.with(|inner| inner.voice_language)
    }

    pub(crate) fn voice_control(&self) -> crate::ui::composer::voice::VoiceControl {
        let slot = self.inner.with(|inner| inner.voice_control);
        slot.with(|s| {
            if let Some(v) = *s {
                return v;
            }
            let owner = self.owner;
            let vc = owner.run(crate::ui::composer::voice::VoiceControl::new);
            *s = Some(vc);
            vc
        })
    }

    pub(crate) fn owner_handle(&self) -> Owner {
        self.owner
    }

    pub fn set_voice_language(&self, pref: peno_chat_presentation::speech::SpeechLanguage) {
        crate::state::voice_prefs::save(pref);
        self.voice_language_signal().set(pref);
    }

    pub fn set_language(&self, language: LanguagePreference) {
        self.language_signal().set(language);
        apply_language(language);
        crate::state::ui_prefs::save_language(language);
        self.call_or_log("set_language", json!({ "language": language.as_str() }));
    }

    pub fn set_theme(&self, theme: ThemePreference) {
        self.theme_signal().set(theme);
        set_color_scheme(theme.appearance());
        crate::state::ui_prefs::save_theme(theme);
        self.call_or_log("set_theme", json!({ "theme": theme.as_str() }));
    }

    pub fn refresh_agents(&self) {
        self.inner
            .with(|inner| inner.skill_cache.borrow_mut().clear());
        self.call_or_log("refresh_agents", json!({}));
    }

    pub fn toggle_agent(&self, kind: ProviderKind) {
        self.call_or_log("toggle_agent", json!({ "provider": kind }));
    }

    pub fn set_agent_enabled(&self, kind: ProviderKind, enabled: bool) {
        self.call_or_log(
            "set_agent_enabled",
            json!({ "provider": kind, "enabled": enabled }),
        );
    }

    pub(crate) fn has_agent_command(&self, status: &AgentStatus) -> bool {
        status.installed
            || self.agent_launch_signal().with(|configs| {
                configs
                    .get(&status.kind)
                    .is_some_and(LaunchConfig::has_command)
            })
    }

    pub fn is_status_selectable(&self, status: &AgentStatus) -> bool {
        status.enabled && self.has_agent_command(status)
    }

    pub fn is_agent_available(&self, kind: ProviderKind) -> bool {
        self.agents_signal().with_untracked(|list| {
            list.iter()
                .any(|status| status.kind == kind && self.is_status_selectable(status))
        })
    }

    pub fn selectable_agents(&self) -> Vec<ProviderKind> {
        self.agents_signal().with_untracked(|list| {
            list.iter()
                .filter(|status| self.is_status_selectable(status))
                .map(|status| status.kind)
                .collect()
        })
    }

    fn resolve_default_agent(
        available: Vec<ProviderKind>,
        preferred: Option<ProviderKind>,
    ) -> ProviderKind {
        if let Some(preferred) = preferred
            && available.contains(&preferred)
        {
            return preferred;
        }
        if available.contains(&DEFAULT_PROVIDER) {
            DEFAULT_PROVIDER
        } else {
            available.first().copied().unwrap_or(DEFAULT_PROVIDER)
        }
    }

    pub fn effective_default_agent(&self) -> ProviderKind {
        let available: Vec<ProviderKind> = self
            .agents_signal()
            .get()
            .into_iter()
            .filter(|status| self.is_status_selectable(status))
            .map(|status| status.kind)
            .collect();
        let preferred = self.default_agent_signal().get();
        Self::resolve_default_agent(available, preferred)
    }

    pub fn set_default_agent(&self, kind: ProviderKind) {
        self.call_or_log("set_default_agent", json!({ "provider": kind }));
    }

    pub fn remember_last_used_signal(&self) -> Signal<bool> {
        self.inner.with(|inner| inner.remember_last_used)
    }

    pub fn set_remember_last_used(&self, enabled: bool) {
        self.call_or_log("set_remember_last_used", json!({ "enabled": enabled }));
    }

    pub fn settings_tab_signal(&self) -> Signal<SettingsTab> {
        self.inner.with(|inner| inner.settings_tab)
    }

    pub fn set_settings_tab(&self, tab: SettingsTab) {
        self.settings_tab_signal().set(tab);
    }

    pub fn open_settings(&self) {
        self.settings_tab_signal().set(SettingsTab::General);
        self.settings_open_signal().set(true);
    }

    pub fn open_settings_at(&self, tab: SettingsTab) {
        self.settings_tab_signal().set(tab);
        self.settings_open_signal().set(true);
    }

    pub fn close_settings(&self) {
        self.settings_open_signal().set(false);
        self.settings_tab_signal().set(SettingsTab::General);
    }

    pub fn toggle_settings(&self) {
        let open = self.settings_open_signal().with_untracked(|open| *open);
        if open {
            self.close_settings();
        } else {
            self.open_settings();
        }
    }

    pub(crate) fn rename_target(&self) -> Signal<Option<RenameTarget>> {
        self.inner.with(|inner| inner.rename_target)
    }

    pub fn request_rename_active_session(&self) {
        if let (Some(workspace), Some(session)) = (self.active_workspace(), self.active_session()) {
            self.rename_target()
                .set(Some(RenameTarget::Session(workspace.id, session.id)));
        }
    }

    pub fn sidebar_search_focus_request_signal(&self) -> Signal<bool> {
        self.inner.with(|inner| inner.sidebar_search_focus_request)
    }

    pub fn request_sidebar_search_focus(&self) {
        if self.main_pane_signal().get_untracked() == MainPane::Remote {
            self.open_sessions();
        }
        self.sidebar_search_focus_request_signal().set(true);
    }

    pub fn clear_sidebar_search_focus_request(&self) {
        self.sidebar_search_focus_request_signal().set(false);
    }

    pub fn workspace_settings_signal(&self) -> Signal<Option<WorkspaceId>> {
        self.inner.with(|inner| inner.workspace_settings)
    }

    pub fn open_workspace_settings(&self, id: WorkspaceId) {
        self.workspace_settings_signal().set(Some(id));
    }

    pub fn close_workspace_settings(&self) {
        self.workspace_settings_signal().set(None);
    }
}
