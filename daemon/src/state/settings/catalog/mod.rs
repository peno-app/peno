//! Shared per-provider model catalog cache and session seeding.

use super::super::*;

mod probe;

/// How long a listed provider catalog is trusted before a background refresh.
const MODEL_CATALOG_TTL_MS: u64 = 6 * 60 * 60 * 1000;
/// Hold-off before re-probing a provider whose last probe listed nothing.
const MODEL_CATALOG_FAILURE_HOLD_MS: u64 = 30 * 1000;
/// Delay after launch overrides change before re-validating the cached catalog.
const CATALOG_REVALIDATE_DEBOUNCE_MS: u64 = 600;

/// Effort choices reported alongside a provider's model catalog.
#[derive(Debug, Clone, Default, PartialEq)]
pub(in crate::state) struct LiveEfforts {
    pub options: Vec<EffortOption>,
    pub config_id: Option<String>,
    pub selected: Option<String>,
    pub allow_default: bool,
}

impl Store {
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

    /// Launch/environment fingerprint a catalog listing belongs to; changed
    /// overrides, binary paths or CLI versions invalidate the cached listing.
    pub(super) fn catalog_input_base(&self, kind: ProviderKind) -> String {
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

    pub(super) fn agent_cli_version(&self, kind: ProviderKind) -> Option<String> {
        self.agents_signal().with_untracked(|list| {
            list.iter()
                .find(|status| status.kind == kind)
                .and_then(|status| status.version.clone())
        })
    }

    pub(super) fn catalog_is_fresh(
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
        if let (Some(stored), Some(current)) = (catalog.cli_version.as_deref(), version)
            && stored != current
        {
            return false;
        }
        true
    }

    /// Seed the session from the shared provider catalog (when available) and
    /// refresh that catalog in the background when missing or stale.
    pub(in crate::state) fn prefetch_session_catalog(&self, session_id: SessionId) {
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
    pub(in crate::state) fn seed_session_from_catalog(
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
            if awaiting
                && model.meta.get_untracked().model.is_none()
                && let Some(chosen) = self.default_model_for(kind)
            {
                self.apply_session_model_choice(model, chosen);
                self.clear_awaiting_default_model(model.id);
                return true;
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
            if let Some(rt) = i.runtime.get_mut(&model.id)
                && !rt.model.meta.get_untracked().started
            {
                rt.pending_model = Some(chosen.clone());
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

    pub(super) fn mark_catalog_unavailable(&self, kind: ProviderKind) {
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

    pub(super) fn apply_catalog_probe(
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
            entry.model_efforts.clear();
            if let Some(key) = entry
                .models
                .iter()
                .find(|model| model.is_default)
                .map(ModelInfo::key)
            {
                entry.model_efforts.insert(key, Some(entry.efforts.clone()));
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
    pub(in crate::state) fn record_live_models(&self, kind: ProviderKind, models: Vec<ModelInfo>) {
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
    pub(in crate::state) fn record_live_efforts(&self, kind: ProviderKind, efforts: LiveEfforts) {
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

    /// A live session reported the effort choices of its active model; cache
    /// them per model (including an empty list) so hover menus know whether the
    /// model has choices before probing it again.
    pub(in crate::state) fn record_live_model_efforts(
        &self,
        kind: ProviderKind,
        model_key: String,
        options: Vec<EffortOption>,
    ) {
        if !provider::provider(kind).effort_tracks_model_config() {
            return;
        }
        self.agent_models_signal().update(|catalogs| {
            catalogs
                .entry(kind)
                .or_default()
                .model_efforts
                .insert(model_key, Some(options));
        });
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
                if entry.cli_version.is_none()
                    && entry.input_stamp.as_deref() == Some(base.as_str())
                    && let Some(version) = &version
                {
                    entry.cli_version = Some(version.clone());
                    version_backfilled = true;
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

    pub(super) fn schedule_catalog_revalidation(&self) {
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
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog(fetched_at: Option<u64>) -> AgentModelCatalog {
        AgentModelCatalog {
            loaded: true,
            fetched_at,
            input_stamp: Some("stamp".into()),
            cli_version: Some("1.0".into()),
            ..AgentModelCatalog::default()
        }
    }

    #[test]
    fn catalog_freshness_requires_loaded_listing_with_timestamp() {
        assert!(!Store::catalog_is_fresh(
            &AgentModelCatalog::default(),
            "stamp",
            Some("1.0"),
            1_000
        ));
        let mut unloaded = catalog(Some(1_000));
        unloaded.loaded = false;
        assert!(!Store::catalog_is_fresh(
            &unloaded,
            "stamp",
            Some("1.0"),
            1_000
        ));
        assert!(!Store::catalog_is_fresh(
            &catalog(None),
            "stamp",
            Some("1.0"),
            1_000
        ));
    }

    #[test]
    fn catalog_freshness_expires_at_ttl_boundary() {
        let fetched = 1_000;
        let now = fetched + MODEL_CATALOG_TTL_MS - 1;
        let listing = catalog(Some(fetched));
        assert!(Store::catalog_is_fresh(&listing, "stamp", Some("1.0"), now));
        assert!(!Store::catalog_is_fresh(
            &listing,
            "stamp",
            Some("1.0"),
            now + 1
        ));
    }

    #[test]
    fn catalog_freshness_tracks_launch_stamp_and_cli_version() {
        let now = 2_000;
        let listing = catalog(Some(1_500));
        assert!(Store::catalog_is_fresh(&listing, "stamp", Some("1.0"), now));
        assert!(!Store::catalog_is_fresh(
            &listing,
            "other",
            Some("1.0"),
            now
        ));
        let mut unstamped = listing.clone();
        unstamped.input_stamp = None;
        assert!(!Store::catalog_is_fresh(
            &unstamped,
            "stamp",
            Some("1.0"),
            now
        ));
        assert!(!Store::catalog_is_fresh(
            &listing,
            "stamp",
            Some("2.0"),
            now
        ));
        assert!(Store::catalog_is_fresh(&listing, "stamp", None, now));
        let mut unversioned = listing;
        unversioned.cli_version = None;
        assert!(Store::catalog_is_fresh(
            &unversioned,
            "stamp",
            Some("2.0"),
            now
        ));
    }
}
