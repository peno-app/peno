//! Short-lived provider process probe for the shared model catalog.

use super::super::super::*;
use super::{CatalogProbeToken, LiveEfforts};

fn probe_extra_args(prov: &'static dyn Provider) -> (Vec<String>, Option<tempfile::TempDir>) {
    let Ok(dir) = tempfile::tempdir() else {
        return (Vec::new(), None);
    };
    let extra = prov.catalog_probe_args(dir.path());
    if extra.is_empty() {
        return (Vec::new(), None);
    }
    (extra, Some(dir))
}

impl Store {
    /// Load the model catalog for `kind` once, using a short-lived provider
    /// process; the result updates `agent_models_signal` and every session
    /// that has not listed its own catalog. Fresh cached catalogs are reused
    /// without spawning anything.
    pub fn ensure_agent_models_loaded(&self, kind: ProviderKind) {
        self.ensure_agent_models_loaded_inner(kind, false);
    }

    /// Explicitly refresh a provider's catalog. With `force`, bypass TTL and
    /// failure backoff, and supersede any probe already in flight.
    pub fn refresh_agent_models(&self, kind: ProviderKind, force: bool) {
        self.ensure_agent_models_loaded_inner(kind, force);
    }

    fn ensure_agent_models_loaded_inner(&self, kind: ProviderKind, force: bool) {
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
        if !force {
            if catalog.loading {
                return;
            }
            if Self::catalog_is_fresh(kind, &catalog, &base, version.as_deref(), now) {
                return;
            }
            if catalog.next_retry_at.is_some_and(|retry| now < retry) {
                return;
            }
        }
        let mut generation = 0;
        self.agent_models_signal().update(|catalogs| {
            let entry = catalogs.entry(kind).or_default();
            entry.probe_generation = entry.probe_generation.saturating_add(1);
            entry.loading = true;
            entry.last_attempt_at = Some(now);
            if force {
                entry.next_retry_at = None;
                entry.failed_at = None;
            }
            generation = entry.probe_generation;
        });
        let token = CatalogProbeToken {
            generation,
            base,
            cli_version: version,
            force,
        };
        let cwd = self.probe_cwd();
        let prov = provider::provider(kind);
        let proxy = self.proxy_config();
        let resolved = provider::resolve_launch(
            prov,
            &launch,
            detect::detected_path(kind).map(|path| path.to_string_lossy().into_owned()),
            None,
            None,
            prov.default_permission_mode(),
            proxy.as_ref(),
        );
        let adapter = prov.adapter_for(None, &launch);
        let mut args = resolved.args;
        let (extra_args, probe_dir) = probe_extra_args(prov);
        args.extend(extra_args);
        let (handle, events) = spawn_process(
            resolved.program,
            args,
            resolved.env,
            resolved.env_unset,
            cwd.clone(),
            adapter,
        );
        for line in prov.catalog_initial_lines(&cwd, prov.default_permission_mode(), &launch) {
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
                let _probe_dir = probe_dir;
                let (models, efforts) = background(probe_catalog(kind, prov, handle, events, cwd))
                    .await
                    .unwrap_or_default();
                store.apply_catalog_probe(kind, token, models, efforts);
            });
        });
    }

    /// Probe the effort choices for one model of a provider whose effort
    /// config follows the active model (Qoder). Cached per-model choices are
    /// reused; failures leave the entry unknown so a later open can retry.
    pub fn ensure_agent_model_efforts_loaded(&self, kind: ProviderKind, model: &ModelInfo) {
        let prov = provider::provider(kind);
        if !prov.effort_tracks_model_config() || model.id.is_empty() {
            return;
        }
        let key = model.key();
        if !model.reasoning_efforts.is_empty() {
            let options = model.reasoning_efforts.clone();
            self.agent_models_signal().update(|catalogs| {
                catalogs
                    .entry(kind)
                    .or_default()
                    .model_efforts
                    .insert(key, Some(options));
            });
            self.save_state();
            return;
        }
        let catalogs = self.agent_models_signal();
        let already_known = catalogs.with_untracked(|catalogs| {
            let Some(catalog) = catalogs.get(&kind) else {
                return false;
            };
            catalog.model_efforts.contains_key(&key)
                || catalog
                    .models
                    .iter()
                    .any(|option| option.is_default && model.same_model(option))
        });
        if already_known {
            return;
        }
        let launch = self.agent_launch_config(kind);
        let installed = self.agents_signal().with_untracked(|list| {
            list.iter()
                .any(|status| status.kind == kind && status.installed)
        });
        if !installed && !launch.has_command() {
            return;
        }
        self.agent_models_signal().update(|catalogs| {
            catalogs
                .entry(kind)
                .or_default()
                .model_efforts
                .insert(key.clone(), None);
        });
        let cwd = self.probe_cwd();
        let proxy = self.proxy_config();
        let resolved = provider::resolve_launch(
            prov,
            &launch,
            detect::detected_path(kind).map(|path| path.to_string_lossy().into_owned()),
            None,
            None,
            prov.default_permission_mode(),
            proxy.as_ref(),
        );
        let adapter = prov.adapter_for(None, &launch);
        let mut args = resolved.args;
        let (extra_args, probe_dir) = probe_extra_args(prov);
        args.extend(extra_args);
        let (handle, events) = spawn_process(
            resolved.program,
            args,
            resolved.env,
            resolved.env_unset,
            cwd.clone(),
            adapter,
        );
        for line in prov.catalog_initial_lines(&cwd, prov.default_permission_mode(), &launch) {
            handle.send_line(line);
        }
        let store = *self;
        let target = model.clone();
        self.owner.run(|| {
            spawn(async move {
                let _probe_dir = probe_dir;
                let options =
                    background(probe_model_efforts(kind, prov, handle, events, cwd, target))
                        .await
                        .unwrap_or(None);
                store.apply_model_effort_probe(kind, key, options);
            });
        });
    }

    fn probe_cwd(&self) -> PathBuf {
        self.active_workspace()
            .map(|workspace| PathBuf::from(workspace.path.get_untracked().as_ref()))
            .filter(|path| path.is_dir())
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .filter(|path| path.is_dir())
            .unwrap_or_else(std::env::temp_dir)
    }

    fn apply_model_effort_probe(
        &self,
        kind: ProviderKind,
        key: String,
        options: Option<Vec<EffortOption>>,
    ) {
        let has_options = options.as_ref().is_some_and(|options| !options.is_empty());
        self.agent_models_signal().update(|catalogs| {
            let entry = catalogs.entry(kind).or_default();
            match options {
                Some(options) => {
                    entry.model_efforts.insert(key.clone(), Some(options));
                }
                None => {
                    entry.model_efforts.remove(&key);
                }
            }
        });
        if has_options {
            let sessions: Vec<SessionModel> = self
                .inner
                .with(|inner| inner.runtime.values().map(|rt| rt.model).collect());
            for session in sessions {
                let matches = session.meta.with_untracked(|meta| {
                    meta.provider == kind
                        && meta.model.as_ref().is_some_and(|model| model.key() == key)
                });
                if matches {
                    self.sync_tracked_effort_from_catalog(session);
                }
            }
        }
        self.save_state();
    }
}

/// Ask the provider to delete the disposable session created by a probe and
/// give it a moment to process the request before stdin closes.
async fn dispose_probe_session(
    prov: &'static dyn Provider,
    handle: &crate::agent::runtime::ChildHandle,
    session_id: Option<&str>,
) {
    if let Some(line) = session_id.and_then(|id| prov.dispose_session_line(id)) {
        handle.send_line(line);
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
    }
}

async fn probe_model_efforts(
    kind: ProviderKind,
    prov: &'static dyn Provider,
    handle: crate::agent::runtime::ChildHandle,
    mut events: tokio::sync::mpsc::Receiver<RuntimeEvent>,
    cwd: PathBuf,
    model: ModelInfo,
) -> Option<Vec<EffortOption>> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(15);
    let mut switched = false;
    let mut session_id: Option<String> = None;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        match tokio::time::timeout(remaining, events.recv()).await {
            Ok(Some(RuntimeEvent::Agent(AgentEvent::ProviderReady))) => {
                if let Some(line) = prov.session_open_line(&cwd, None) {
                    handle.send_line(line);
                }
            }
            Ok(Some(RuntimeEvent::Agent(AgentEvent::SessionStarted {
                session_id: started_session,
                ..
            }))) if !switched => {
                if started_session.is_some() {
                    session_id = started_session;
                }
                let Some(id) = session_id.as_deref() else {
                    continue;
                };
                let Some(line) = prov.set_model_line(Some(id), &model) else {
                    break;
                };
                handle.send_line(line);
                switched = true;
            }
            Ok(Some(RuntimeEvent::Agent(AgentEvent::ReasoningEffortsListed {
                options, ..
            }))) if switched => {
                dispose_probe_session(prov, &handle, session_id.as_deref()).await;
                drop(handle);
                return Some(options);
            }
            Ok(Some(RuntimeEvent::SpawnFailed(error))) => {
                log::warn!(
                    "Failed to load thinking levels for {}: {error}",
                    kind.display_name()
                );
                break;
            }
            Ok(Some(RuntimeEvent::Exited(_))) | Ok(None) => break,
            Err(_) => break,
            Ok(Some(_)) => {}
        }
    }
    dispose_probe_session(prov, &handle, session_id.as_deref()).await;
    drop(handle);
    None
}

/// Collect the catalog listing and effort choices from a probe process,
/// waiting at most 15 seconds for the handshake and replies.
async fn probe_catalog(
    kind: ProviderKind,
    prov: &'static dyn Provider,
    handle: crate::agent::runtime::ChildHandle,
    mut events: tokio::sync::mpsc::Receiver<RuntimeEvent>,
    cwd: PathBuf,
) -> (Vec<ModelInfo>, Option<LiveEfforts>) {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(15);
    let mut models = Vec::new();
    let mut efforts: Option<LiveEfforts> = None;
    let mut observed_model: Option<String> = None;
    let mut session_id: Option<String> = None;
    let mut saw_models = false;
    let cleanup = prov.disposes_probe_sessions();
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        match tokio::time::timeout(remaining, events.recv()).await {
            Ok(Some(RuntimeEvent::Agent(AgentEvent::ProviderReady))) => {
                if let Some(line) = prov.session_open_line(&cwd, None) {
                    handle.send_line(line);
                }
            }
            Ok(Some(RuntimeEvent::Agent(AgentEvent::ModelsListed { models: listed }))) => {
                models = listed;
                if prov.reports_effort_with_models() {
                    saw_models = true;
                } else {
                    break;
                }
            }
            Ok(Some(RuntimeEvent::Agent(AgentEvent::ReasoningEffortsListed {
                config_id,
                options,
                selected,
                allow_default,
            }))) => {
                efforts = Some(LiveEfforts {
                    options,
                    config_id,
                    selected,
                    allow_default,
                });
                if saw_models && (!cleanup || session_id.is_some()) {
                    break;
                }
            }
            Ok(Some(RuntimeEvent::Agent(AgentEvent::SessionStarted {
                session_id: started_session,
                model,
                ..
            }))) => {
                if started_session.is_some() {
                    session_id = started_session;
                }
                if let Some(model) = model {
                    observed_model = Some(model);
                }
                if saw_models && (!cleanup || session_id.is_some()) {
                    break;
                }
            }
            Ok(Some(RuntimeEvent::Agent(AgentEvent::TurnFinished(_)))) => {
                if saw_models {
                    break;
                }
            }
            Ok(Some(RuntimeEvent::SpawnFailed(error))) => {
                log::warn!("Failed to load models for {}: {error}", kind.display_name());
                break;
            }
            Ok(Some(RuntimeEvent::Exited(_))) | Ok(None) => break,
            Ok(Some(_)) => {}
            Err(_) => break,
        }
    }
    dispose_probe_session(prov, &handle, session_id.as_deref()).await;
    drop(handle);
    if !models.is_empty()
        && !models.iter().any(|model| model.is_default)
        && let Some(observed) = observed_model.as_deref()
        && let Some(target) = models
            .iter_mut()
            .find(|model| model.id == observed || model.resolved.as_deref() == Some(observed))
    {
        target.is_default = true;
    }
    (models, efforts)
}
