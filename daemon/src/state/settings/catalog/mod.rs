//! Shared per-provider model catalog cache and session seeding.

use super::super::*;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

mod probe;

/// Delay after launch overrides change before re-validating the cached catalog.
const CATALOG_REVALIDATE_DEBOUNCE_MS: u64 = 600;

/// Identifies one probe attempt. Results from an older generation or a launch
/// configuration that changed while the probe ran are discarded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CatalogProbeToken {
    pub generation: u64,
    pub base: String,
    pub cli_version: Option<String>,
    pub force: bool,
}

/// Effort choices reported alongside a provider's model catalog.
#[derive(Debug, Clone, Default, PartialEq)]
pub(in crate::state) struct LiveEfforts {
    pub options: Vec<EffortOption>,
    pub config_id: Option<String>,
    pub selected: Option<String>,
    pub allow_default: bool,
}

/// Config files/directories whose contents can change a provider's model list
/// without changing its executable or launch overrides.
fn catalog_config_paths(
    kind: ProviderKind,
    home: Option<&Path>,
    cwd: Option<&Path>,
) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let env_path = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    match kind {
        ProviderKind::Claude => {
            if let Some(home) = home {
                paths.push(home.join(".claude/settings.json"));
                paths.push(home.join(".claude.json"));
            }
        }
        ProviderKind::Pi => {
            if let Some(home) = home {
                paths.push(home.join(".pi/agent/models.json"));
                paths.push(home.join(".pi/agent/settings.json"));
                paths.push(home.join(".pi/agent/extensions"));
            }
        }
        ProviderKind::Codex => {
            let root = env_path("CODEX_HOME").or_else(|| home.map(|home| home.join(".codex")));
            if let Some(root) = root {
                paths.push(root.join("config.toml"));
                paths.push(root.join("auth.json"));
                paths.push(root.join("models_cache.json"));
            }
            if let Some(cwd) = cwd {
                paths.push(cwd.join(".codex/config.toml"));
            }
        }
        ProviderKind::OpenCode => {
            let config_root =
                env_path("XDG_CONFIG_HOME").or_else(|| home.map(|home| home.join(".config")));
            if let Some(root) = config_root {
                paths.push(root.join("opencode/opencode.json"));
                paths.push(root.join("opencode/opencode.jsonc"));
            }
            if let Some(cwd) = cwd {
                paths.push(cwd.join("opencode.json"));
                paths.push(cwd.join("opencode.jsonc"));
            }
        }
        ProviderKind::Qoder => {
            if let Some(home) = home {
                paths.push(home.join(".qoder/config.json"));
                paths.push(home.join(".qoder/settings.json"));
            }
        }
        ProviderKind::CodeBuddy => {
            if let Some(home) = home {
                paths.push(home.join(".codebuddy/config.json"));
                paths.push(home.join(".codebuddy/settings.json"));
            }
        }
        ProviderKind::Antigravity => {
            let root = env_path("ANTIGRAVITY_HOME")
                .or_else(|| home.map(|home| home.join(".gemini/antigravity")));
            if let Some(root) = root {
                paths.push(root.join("settings.json"));
                paths.push(root.join("config.json"));
            }
        }
        ProviderKind::CommandCode => {
            if let Some(home) = home {
                paths.push(home.join(".commandcode/config.json"));
                paths.push(home.join(".commandcode/settings.json"));
            }
        }
        ProviderKind::Dsh => {
            let root = env_path("DSH_HOME").or_else(|| home.map(|home| home.join(".dsh")));
            if let Some(root) = root {
                paths.push(root.join("config.toml"));
                paths.push(root.join("settings.json"));
            }
        }
        ProviderKind::Fx => {
            if let Some(home) = home {
                paths.push(home.join(".fx/config.toml"));
                paths.push(home.join(".fx/settings.json"));
            }
        }
    }
    paths
}

fn hash_path_into(hasher: &mut Sha256, path: &Path) {
    hasher.update(path.to_string_lossy().as_bytes());
    let Ok(meta) = std::fs::metadata(path) else {
        hasher.update(b"missing");
        return;
    };
    if meta.is_dir() {
        let mut entries: Vec<_> = std::fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let name = entry.file_name();
            hasher.update(name.to_string_lossy().as_bytes());
            if let Ok(meta) = entry.metadata() {
                hasher.update(meta.len().to_le_bytes());
                if let Ok(modified) = meta.modified()
                    && let Ok(duration) = modified.duration_since(std::time::UNIX_EPOCH)
                {
                    hasher.update(duration.as_millis().to_le_bytes());
                }
            }
        }
        return;
    }
    const MAX_HASHED_CONFIG_BYTES: u64 = 1024 * 1024;
    if meta.len() <= MAX_HASHED_CONFIG_BYTES
        && let Ok(bytes) = std::fs::read(path)
    {
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
        return;
    }
    hasher.update(meta.len().to_le_bytes());
    if let Ok(modified) = meta.modified()
        && let Ok(duration) = modified.duration_since(std::time::UNIX_EPOCH)
    {
        hasher.update(duration.as_millis().to_le_bytes());
    }
}

pub(super) fn catalog_config_fingerprint(
    kind: ProviderKind,
    home: Option<&Path>,
    cwd: Option<&Path>,
) -> String {
    let mut hasher = Sha256::new();
    for path in catalog_config_paths(kind, home, cwd) {
        hash_path_into(&mut hasher, &path);
    }
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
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
        let model = model.filter(|model| !model.id.is_empty());
        self.default_models_signal().update(|models| match &model {
            Some(model) => {
                if models.get(&kind) != Some(model) {
                    models.insert(kind, model.clone());
                    changed = true;
                }
            }
            None => {
                if models.remove(&kind).is_some() {
                    changed = true;
                }
            }
        });
        let previous_last = self
            .last_models_signal()
            .with_untracked(|models| models.get(&kind).cloned());
        if previous_last != model {
            self.last_models_signal().update(|models| match &model {
                Some(model) => {
                    models.insert(kind, model.clone());
                }
                None => {
                    models.remove(&kind);
                }
            });
            changed = true;
        }
        if changed {
            self.save_state();
            // A saved default effort that the newly selected model cannot run
            // must not linger as a hidden override.
            if let Some(effort) = self.agent_default_effort(kind) {
                let model = self.default_model_for(kind);
                let options = self.agent_model_effort_options(kind, model.as_ref());
                let known = self.agent_model_effort_options_known(kind, model.as_ref());
                if known && !options.iter().any(|option| option.id == effort) {
                    self.update_agent_launch(kind, |config| config.effort.clear());
                }
            }
        }
    }

    /// Launch/environment/config fingerprint a catalog listing belongs to;
    /// changed overrides, binary paths, config files or CLI versions invalidate
    /// the cached listing. The stamp is a digest so launch env secrets are not
    /// written to state.json or snapshots.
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
        let cwd = self
            .active_workspace()
            .map(|workspace| PathBuf::from(workspace.path.get_untracked().as_ref()));
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from);
        let config = catalog_config_fingerprint(kind, home.as_deref(), cwd.as_deref());
        let mut hasher = Sha256::new();
        for part in [
            detected.as_str(),
            launch.command.trim(),
            launch.arguments.trim(),
            launch.env.trim(),
            config.as_str(),
        ] {
            hasher.update((part.len() as u64).to_le_bytes());
            hasher.update(part.as_bytes());
        }
        hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    pub(super) fn agent_cli_version(&self, kind: ProviderKind) -> Option<String> {
        self.agents_signal().with_untracked(|list| {
            list.iter()
                .find(|status| status.kind == kind)
                .and_then(|status| status.version.clone())
        })
    }

    pub(super) fn catalog_is_fresh(
        kind: ProviderKind,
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
        if now.saturating_sub(fetched_at) >= kind.model_catalog_ttl_ms() {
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
        self.seed_session_from_catalog_inner(model, kind, false)
    }

    fn seed_session_from_catalog_inner(
        &self,
        model: SessionModel,
        kind: ProviderKind,
        overwrite_live: bool,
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
        if live && !overwrite_live {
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
        self.apply_catalog_to_sessions_with(kind, false);
    }

    fn apply_catalog_to_sessions_with(&self, kind: ProviderKind, overwrite_live: bool) {
        let sessions: Vec<SessionModel> = self.inner.with(|i| {
            i.runtime
                .values()
                .filter(|rt| {
                    rt.model.meta.get_untracked().provider == kind
                        && (overwrite_live || rt.catalog_source != CatalogSource::Live)
                })
                .map(|rt| rt.model)
                .collect()
        });
        let mut changed = false;
        for session in sessions {
            changed |= self.seed_session_from_catalog_inner(session, kind, overwrite_live);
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
        token: CatalogProbeToken,
        models: Vec<ModelInfo>,
        efforts: Option<LiveEfforts>,
    ) {
        let now = super::helpers::now_unix_millis();
        let current_base = self.catalog_input_base(kind);
        let current_version = self.agent_cli_version(kind);
        let mut restart = false;
        let mut accepted = false;
        self.agent_models_signal().update(|catalogs| {
            let entry = catalogs.entry(kind).or_default();
            // A newer probe or live listing superseded this attempt.
            if entry.probe_generation != token.generation {
                return;
            }
            if entry.loading {
                entry.loading = false;
            }
            // Config/version changed while the probe was in flight: never stamp
            // the old result with the new input stamp.
            if token.base != current_base || token.cli_version != current_version {
                restart = true;
                return;
            }
            accepted = true;
            entry.last_attempt_at = Some(now);
            if models.is_empty() {
                // Keep any older listing on display; back off exponentially.
                entry.loaded = true;
                entry.failed_at = Some(now);
                entry.consecutive_failures = entry.consecutive_failures.saturating_add(1);
                entry.last_error = Some("model probe returned no models".to_owned());
                let delay = kind.catalog_failure_delay_ms(entry.consecutive_failures);
                entry.next_retry_at = Some(now.saturating_add(delay));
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
            let reported_efforts: Vec<(String, Vec<EffortOption>)> = entry
                .models
                .iter()
                .filter(|model| !model.reasoning_efforts.is_empty())
                .map(|model| (model.key(), model.reasoning_efforts.clone()))
                .collect();
            for (key, options) in reported_efforts {
                entry.model_efforts.insert(key, Some(options));
            }
            if let Some(key) = entry
                .models
                .iter()
                .find(|model| model.is_default)
                .map(ModelInfo::key)
            {
                let options = if entry.efforts.is_empty() {
                    entry
                        .model_efforts
                        .get(&key)
                        .and_then(|options| options.clone())
                        .unwrap_or_default()
                } else {
                    entry.efforts.clone()
                };
                entry.model_efforts.insert(key, Some(options));
            }
            entry.loaded = true;
            entry.fetched_at = Some(now);
            entry.input_stamp = Some(token.base);
            entry.cli_version = token.cli_version;
            entry.failed_at = None;
            entry.last_error = None;
            entry.consecutive_failures = 0;
            entry.next_retry_at = None;
        });
        if restart {
            self.ensure_agent_models_loaded(kind);
            return;
        }
        if !accepted {
            return;
        }
        self.apply_catalog_to_sessions_with(kind, token.force);
        self.save_state();
    }

    /// A live session listed its provider's models: share them so new
    /// sessions and Settings open warm without probing again.
    pub(in crate::state) fn record_live_models(&self, kind: ProviderKind, models: Vec<ModelInfo>) {
        if models.is_empty() {
            return;
        }
        let reported_efforts: Vec<(String, Vec<EffortOption>)> = models
            .iter()
            .filter(|model| !model.reasoning_efforts.is_empty())
            .map(|model| (model.key(), model.reasoning_efforts.clone()))
            .collect();
        let base = self.catalog_input_base(kind);
        let version = self.agent_cli_version(kind);
        let now = super::helpers::now_unix_millis();
        self.agent_models_signal().update(|catalogs| {
            let entry = catalogs.entry(kind).or_default();
            // A live observation is newer than any in-flight probe.
            entry.probe_generation = entry.probe_generation.saturating_add(1);
            entry.loading = false;
            entry.models = models;
            for (key, options) in reported_efforts {
                entry.model_efforts.insert(key, Some(options));
            }
            entry.loaded = true;
            entry.fetched_at = Some(now);
            entry.input_stamp = Some(base);
            entry.cli_version = version;
            entry.failed_at = None;
            entry.last_attempt_at = Some(now);
            entry.last_error = None;
            entry.consecutive_failures = 0;
            entry.next_retry_at = None;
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
                fresh = Self::catalog_is_fresh(kind, entry, &base, version.as_deref(), now);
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

    fn empty_store() -> Store {
        unsafe {
            std::env::set_var("NSH_PENO_NO_STATE", "1");
            std::env::set_var("NSH_CLAUDE_BIN", "/nonexistent-peno-test/claude");
        }
        Store::new()
    }

    fn token(_kind: ProviderKind, generation: u64, base: &str) -> CatalogProbeToken {
        CatalogProbeToken {
            generation,
            base: base.to_owned(),
            cli_version: None,
            force: false,
        }
    }

    fn seed_listing(store: Store, kind: ProviderKind, model: &str) -> CatalogProbeToken {
        let base = store.catalog_input_base(kind);
        let mut current = store.agent_model_catalog(kind);
        current.probe_generation = 1;
        current.loading = true;
        store.agent_models_signal().update(|catalogs| {
            catalogs.insert(kind, current.clone());
        });
        store.apply_catalog_probe(
            kind,
            token(kind, 1, &base),
            vec![ModelInfo::from_observed(model)],
            None,
        );
        token(kind, 1, &base)
    }

    #[test]
    fn catalog_freshness_requires_loaded_listing_with_timestamp() {
        assert!(!Store::catalog_is_fresh(
            ProviderKind::Claude,
            &AgentModelCatalog::default(),
            "stamp",
            Some("1.0"),
            1_000
        ));
        let mut unloaded = catalog(Some(1_000));
        unloaded.loaded = false;
        assert!(!Store::catalog_is_fresh(
            ProviderKind::Claude,
            &unloaded,
            "stamp",
            Some("1.0"),
            1_000
        ));
        assert!(!Store::catalog_is_fresh(
            ProviderKind::Claude,
            &catalog(None),
            "stamp",
            Some("1.0"),
            1_000
        ));
    }

    #[test]
    fn catalog_freshness_expires_at_provider_ttl_boundary() {
        let fetched = 1_000;
        let listing = catalog(Some(fetched));
        let claude_ttl = ProviderKind::Claude.model_catalog_ttl_ms();
        assert!(Store::catalog_is_fresh(
            ProviderKind::Claude,
            &listing,
            "stamp",
            Some("1.0"),
            fetched + claude_ttl - 1
        ));
        assert!(!Store::catalog_is_fresh(
            ProviderKind::Claude,
            &listing,
            "stamp",
            Some("1.0"),
            fetched + claude_ttl
        ));

        // Dynamic agents expire after 15 minutes so external config changes
        // become visible without waiting the stable six-hour window.
        let pi_ttl = ProviderKind::Pi.model_catalog_ttl_ms();
        assert!(Store::catalog_is_fresh(
            ProviderKind::Pi,
            &listing,
            "stamp",
            Some("1.0"),
            fetched + pi_ttl - 1
        ));
        assert!(!Store::catalog_is_fresh(
            ProviderKind::Pi,
            &listing,
            "stamp",
            Some("1.0"),
            fetched + pi_ttl
        ));
    }

    #[test]
    fn catalog_freshness_tracks_launch_stamp_and_cli_version() {
        let now = 2_000;
        let listing = catalog(Some(1_500));
        assert!(Store::catalog_is_fresh(
            ProviderKind::Claude,
            &listing,
            "stamp",
            Some("1.0"),
            now
        ));
        assert!(!Store::catalog_is_fresh(
            ProviderKind::Claude,
            &listing,
            "other",
            Some("1.0"),
            now
        ));
        let mut unstamped = listing.clone();
        unstamped.input_stamp = None;
        assert!(!Store::catalog_is_fresh(
            ProviderKind::Claude,
            &unstamped,
            "stamp",
            Some("1.0"),
            now
        ));
        assert!(!Store::catalog_is_fresh(
            ProviderKind::Claude,
            &listing,
            "stamp",
            Some("2.0"),
            now
        ));
        assert!(Store::catalog_is_fresh(
            ProviderKind::Claude,
            &listing,
            "stamp",
            None,
            now
        ));
        let mut unversioned = listing;
        unversioned.cli_version = None;
        assert!(Store::catalog_is_fresh(
            ProviderKind::Claude,
            &unversioned,
            "stamp",
            Some("2.0"),
            now
        ));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn failed_catalog_probe_keeps_listing_and_backs_off() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let store = empty_store();
                let kind = ProviderKind::Claude;
                let first = seed_listing(store, kind, "sonnet");
                assert_eq!(store.agent_model_catalog(kind).models.len(), 1);
                assert_eq!(store.agent_model_catalog(kind).consecutive_failures, 0);

                let base = store.catalog_input_base(kind);
                store.agent_models_signal().update(|catalogs| {
                    catalogs.entry(kind).or_default().probe_generation = 2;
                    catalogs.entry(kind).or_default().loading = true;
                });
                store.apply_catalog_probe(kind, token(kind, 2, &base), Vec::new(), None);
                let entry = store.agent_model_catalog(kind);
                assert_eq!(entry.models.len(), 1, "failed probe must keep old listing");
                assert_eq!(entry.models[0].id, "sonnet");
                assert_eq!(entry.consecutive_failures, 1);
                assert!(entry.last_error.is_some());
                assert!(!entry.loading);
                let delay = entry.next_retry_at.unwrap() - entry.last_attempt_at.unwrap();
                assert_eq!(delay, 30 * 1000);

                store.agent_models_signal().update(|catalogs| {
                    catalogs.entry(kind).or_default().probe_generation = 3;
                    catalogs.entry(kind).or_default().loading = true;
                });
                store.apply_catalog_probe(kind, token(kind, 3, &base), Vec::new(), None);
                let entry = store.agent_model_catalog(kind);
                assert_eq!(entry.consecutive_failures, 2);
                let delay = entry.next_retry_at.unwrap() - entry.last_attempt_at.unwrap();
                assert_eq!(delay, 60 * 1000);

                // A later successful probe clears the failure state and restores freshness.
                store.agent_models_signal().update(|catalogs| {
                    catalogs.entry(kind).or_default().probe_generation = 4;
                    catalogs.entry(kind).or_default().loading = true;
                });
                store.apply_catalog_probe(
                    kind,
                    token(kind, 4, &base),
                    vec![ModelInfo::from_observed("opus")],
                    None,
                );
                let entry = store.agent_model_catalog(kind);
                assert_eq!(entry.models[0].id, "opus");
                assert_eq!(entry.consecutive_failures, 0);
                assert!(entry.last_error.is_none());
                assert!(entry.next_retry_at.is_none());
                assert!(!entry.loading);
                let _ = first;
            })
            .await;
    }

    #[test]
    fn catalog_config_fingerprint_tracks_pi_models_file() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        let cwd = root.path().join("project");
        let models = home.join(".pi/agent/models.json");
        std::fs::create_dir_all(models.parent().unwrap()).unwrap();
        std::fs::create_dir_all(&cwd).unwrap();
        std::fs::write(&models, r#"{"providers":{}}"#).unwrap();
        let before = catalog_config_fingerprint(ProviderKind::Pi, Some(&home), Some(&cwd));
        std::fs::write(&models, r#"{"providers":{"magpie":{}}}"#).unwrap();
        let after = catalog_config_fingerprint(ProviderKind::Pi, Some(&home), Some(&cwd));
        assert_ne!(
            before, after,
            "changing Pi models.json must change the catalog input stamp"
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn catalog_input_stamp_is_hashed_and_tracks_config_changes() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let store = empty_store();
                let kind = ProviderKind::Pi;
                store.agent_launch_signal().update(|configs| {
                    configs.insert(
                        kind,
                        LaunchConfig {
                            command: "pi".to_owned(),
                            env: "API_KEY=super-secret-value".to_owned(),
                            ..LaunchConfig::default()
                        },
                    );
                });
                let base = store.catalog_input_base(kind);
                assert!(!base.contains("super-secret-value"));
                assert_eq!(base.len(), 64, "input stamp is a sha256 hex digest");
                let base_again = store.catalog_input_base(kind);
                assert_eq!(base, base_again);
            })
            .await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn stale_probe_cannot_stamp_new_launch_config_or_overwrite_live_listing() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let store = empty_store();
                let kind = ProviderKind::Claude;
                let base = store.catalog_input_base(kind);
                store.agent_models_signal().update(|catalogs| {
                    let entry = catalogs.entry(kind).or_default();
                    entry.loading = true;
                    entry.probe_generation = 1;
                });
                // The probe started under an older launch configuration.
                store.apply_catalog_probe(
                    kind,
                    token(kind, 1, "old-config-stamp"),
                    vec![ModelInfo::from_observed("stale")],
                    None,
                );
                let entry = store.agent_model_catalog(kind);
                assert!(entry.models.is_empty(), "stale probe result is discarded");
                assert_eq!(entry.input_stamp, None);

                // A live session listing is newer than an in-flight probe.
                store.agent_models_signal().update(|catalogs| {
                    let entry = catalogs.entry(kind).or_default();
                    entry.loading = true;
                    entry.probe_generation = 2;
                });
                store.record_live_models(kind, vec![ModelInfo::from_observed("live")]);
                store.apply_catalog_probe(
                    kind,
                    token(kind, 2, &base),
                    vec![ModelInfo::from_observed("probe")],
                    None,
                );
                let entry = store.agent_model_catalog(kind);
                assert_eq!(entry.models.len(), 1);
                assert_eq!(entry.models[0].id, "live");
            })
            .await;
    }
}
