//! Local agent detection, enablement and default selection.

use super::super::*;

impl Store {
    /// Re-probe installed agent CLIs on this machine, keeping enabled choices.
    pub fn refresh_agents(&self) {
        let previous = self.default_new_provider();
        let keep_default = self.is_agent_available(previous);
        let disabled = self.disabled_agent_names();
        // Clear failure holds so a rescan retries providers whose last probe failed.
        self.agent_models_signal().update(|catalogs| {
            for entry in catalogs.values_mut() {
                entry.failed_at = None;
            }
        });
        self.agents_signal().set(detect_agent_statuses(&disabled));
        self.normalize_default_agent();
        // Installing a higher-priority provider must not silently switch an
        // existing implicit default. Save it only if the fallback would change.
        if keep_default
            && self.is_agent_available(previous)
            && self.default_new_provider() != previous
        {
            self.default_agent_signal().set(Some(previous));
        }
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
                let handle = crate::compat::blocking(move || {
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
        self.sync_quota_provider_with_agent(kind, enabled);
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
            list.iter()
                .any(|status| status.kind == kind && self.is_status_selectable(status))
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
    pub(in crate::state) fn default_new_provider(&self) -> ProviderKind {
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
        // Resolve availability before borrowing the runtime: both use the same store.
        let available = self.selectable_agents();
        let Some(&fallback) = available.first() else {
            return;
        };
        let ids: Vec<SessionId> = self.inner.with(|i| {
            i.runtime
                .iter()
                .filter_map(|(id, rt)| {
                    rt.model.meta.with_untracked(|meta| {
                        (!meta.started && !available.contains(&meta.provider)).then_some(*id)
                    })
                })
                .collect()
        });
        for id in ids {
            self.set_session_provider(id, fallback);
        }
    }
}

pub(super) fn resolve_default_agent(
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

pub(in crate::state) fn detect_agent_statuses(disabled: &HashSet<String>) -> Vec<AgentStatus> {
    let paths = detect::search_paths();
    ALL_PROVIDERS
        .iter()
        .copied()
        .map(|kind| {
            let path = detect::resolve_program(&provider::provider(kind).program(), &paths)
                .and_then(|path| detect::verify_program(kind, path));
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
