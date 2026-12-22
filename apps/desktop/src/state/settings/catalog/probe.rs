//! Short-lived provider process probe for the shared model catalog.

use super::super::super::*;
use super::{LiveEfforts, MODEL_CATALOG_FAILURE_HOLD_MS};

impl Store {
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
}
