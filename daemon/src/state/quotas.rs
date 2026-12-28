//! Quota state transitions on the daemon store.

use crate::agent::provider::ProviderKind;
use crate::compat::prelude::*;
use crate::quota::{ProviderQuota, QuotaError, QuotaStatus, SUPPORTED_PROVIDERS};

use super::{AgentStatus, Store};

pub(super) fn effective_quota_providers(
    agents: &[AgentStatus],
    explicit: Option<&[ProviderKind]>,
) -> Vec<ProviderKind> {
    match explicit {
        Some(selected) => SUPPORTED_PROVIDERS
            .iter()
            .copied()
            .filter(|kind| selected.contains(kind))
            .collect(),
        None => SUPPORTED_PROVIDERS
            .iter()
            .copied()
            .filter(|kind| {
                agents
                    .iter()
                    .any(|status| status.kind == *kind && status.enabled)
            })
            .collect(),
    }
}

fn sort_quotas(quotas: &mut [ProviderQuota]) {
    quotas.sort_by_key(|quota| {
        SUPPORTED_PROVIDERS
            .iter()
            .position(|provider| *provider == quota.provider)
            .unwrap_or(usize::MAX)
    });
}

impl Store {
    pub fn quotas_signal(&self) -> Signal<Vec<ProviderQuota>> {
        self.inner.with(|inner| inner.quotas)
    }

    pub fn quota_refresh_pending_signal(&self) -> Signal<Vec<ProviderKind>> {
        self.inner.with(|inner| inner.quota_refresh_pending)
    }

    pub fn quota_refresh_in_flight_signal(&self) -> Signal<Vec<ProviderKind>> {
        self.inner.with(|inner| inner.quota_refresh_in_flight)
    }

    pub fn quota_providers_signal(&self) -> Signal<Option<Vec<ProviderKind>>> {
        self.inner.with(|inner| inner.quota_providers)
    }

    /// Providers eligible for account discovery. Selection is not proof of a sign-in.
    /// An explicit selection wins; otherwise follow the agents' enabled state.
    pub fn quota_enabled_providers(&self) -> Vec<ProviderKind> {
        let explicit = self
            .quota_providers_signal()
            .with_untracked(|value| value.clone());
        let agents = self.agents_signal().with_untracked(|list| list.clone());
        effective_quota_providers(&agents, explicit.as_deref())
    }

    /// Toggle one provider's usage. The first explicit change freezes the
    /// current effective set as a saved selection.
    pub fn set_quota_provider_enabled(&self, kind: ProviderKind, enabled: bool) {
        if !SUPPORTED_PROVIDERS.contains(&kind) {
            return;
        }
        let current = self.quota_enabled_providers();
        if current.contains(&kind) == enabled {
            return;
        }
        let next = SUPPORTED_PROVIDERS
            .iter()
            .copied()
            .filter(|provider| {
                if *provider == kind {
                    enabled
                } else {
                    current.contains(provider)
                }
            })
            .collect::<Vec<_>>();
        self.quota_providers_signal().set(Some(next));
        self.save_state();
        if enabled {
            self.request_quota_refresh(Some(kind));
        } else {
            self.remove_quota_provider(kind);
        }
    }

    /// Keep the default (agent-following) quota set in sync when an agent is
    /// enabled or disabled in Settings.
    pub(super) fn sync_quota_provider_with_agent(&self, kind: ProviderKind, enabled: bool) {
        if !SUPPORTED_PROVIDERS.contains(&kind) {
            return;
        }
        if self
            .quota_providers_signal()
            .with_untracked(|value| value.is_none())
        {
            if enabled {
                self.request_quota_refresh(Some(kind));
            } else {
                self.remove_quota_provider(kind);
            }
        }
    }

    fn remove_quota_provider(&self, kind: ProviderKind) {
        let signal = self.quotas_signal();
        let mut quotas = signal.get_untracked();
        let before = quotas.len();
        quotas.retain(|quota| quota.provider != kind);
        if quotas.len() != before {
            signal.set(quotas);
        }
        let pending_signal = self.quota_refresh_pending_signal();
        let pending = pending_signal.get_untracked();
        if pending.contains(&kind) {
            pending_signal.set(
                pending
                    .into_iter()
                    .filter(|provider| *provider != kind)
                    .collect(),
            );
        }
    }

    /// Queue a refresh for one provider, or every selected provider when
    /// `provider` is `None`. Requests for providers already queued or in flight
    /// are coalesced; disabled providers are ignored.
    pub fn request_quota_refresh(&self, provider: Option<ProviderKind>) {
        let enabled = self.quota_enabled_providers();
        let targets = match provider {
            Some(provider) if enabled.contains(&provider) => vec![provider],
            Some(_) => Vec::new(),
            None => enabled,
        };
        if targets.is_empty() {
            return;
        }
        let pending_signal = self.quota_refresh_pending_signal();
        let mut pending = pending_signal.get_untracked();
        let in_flight = self.quota_refresh_in_flight_signal().get_untracked();
        let before = pending.len();
        for target in targets {
            if !pending.contains(&target) && !in_flight.contains(&target) {
                pending.push(target);
            }
        }
        if pending.len() != before {
            self.mark_known_quotas_loading(&pending[before..]);
            pending_signal.set(pending);
        }
    }

    pub fn take_quota_refresh_pending(&self) -> Vec<ProviderKind> {
        let signal = self.quota_refresh_pending_signal();
        let pending = signal.get_untracked();
        if !pending.is_empty() {
            signal.set(Vec::new());
        }
        pending
    }

    /// Mark the targeted cards as refreshing while keeping the last known numbers.
    pub fn begin_quota_refresh(&self, providers: &[ProviderKind]) {
        self.quota_refresh_in_flight_signal()
            .set(providers.to_vec());
        self.mark_known_quotas_loading(providers);
    }

    fn mark_known_quotas_loading(&self, providers: &[ProviderKind]) {
        let signal = self.quotas_signal();
        let mut quotas = signal.get_untracked();
        let mut changed = false;
        for quota in &mut quotas {
            if providers.contains(&quota.provider)
                && (quota.status != QuotaStatus::Loading
                    || quota.error.is_some()
                    || quota.retry_after_ms.is_some())
            {
                quota.status = QuotaStatus::Loading;
                quota.error = None;
                quota.retry_after_ms = None;
                changed = true;
            }
        }
        if changed {
            signal.set(quotas);
        }
    }

    /// First-load placeholders are only valid after the adapter found credentials.
    /// Existing cards already carry the last reading and must not be overwritten.
    pub(crate) fn quota_account_found(&self, provider: ProviderKind) {
        if self.quota_enabled_providers().contains(&provider)
            && !self
                .quotas_signal()
                .with_untracked(|cards| cards.iter().any(|q| q.provider == provider))
        {
            self.quotas_signal().update(|cards| {
                cards.push(ProviderQuota::loading(provider));
                sort_quotas(cards);
            });
        }
    }

    /// A failed worker cannot tell us whether any undiscovered account exists.
    pub(crate) fn fail_known_quotas(&self, providers: &[ProviderKind], error: QuotaError) {
        let failures = self.quotas_signal().with_untracked(|cards| {
            cards
                .iter()
                .filter(|card| providers.contains(&card.provider))
                .map(|card| ProviderQuota::error(card.provider, error.clone()))
                .collect()
        });
        self.apply_quota_results(failures);
    }

    pub fn finish_quota_refresh(&self) {
        self.quota_refresh_in_flight_signal().set(Vec::new());
    }

    /// Store refreshed cards, keeping the last successful numbers when a refresh fails.
    pub fn apply_quota_results(&self, results: Vec<ProviderQuota>) {
        if results.is_empty() {
            return;
        }
        let enabled = self.quota_enabled_providers();
        let signal = self.quotas_signal();
        let mut quotas = signal.get_untracked();
        let mut changed = false;
        for result in results {
            if !enabled.contains(&result.provider) {
                continue;
            }
            changed = true;
            if result.status == QuotaStatus::Error && result.error == Some(QuotaError::NotSignedIn)
            {
                quotas.retain(|quota| quota.provider != result.provider);
                continue;
            }
            let merged = if result.status == QuotaStatus::Error
                && let Some(previous) = quotas
                    .iter()
                    .find(|quota| quota.provider == result.provider)
                && (result.account.is_none() || result.account == previous.account)
            {
                let mut merged = result;
                if merged.windows.is_empty() {
                    merged.windows = previous.windows.clone();
                    merged.plan = merged.plan.or_else(|| previous.plan.clone());
                }
                merged.account = merged.account.or_else(|| previous.account.clone());
                merged.updated_at_ms = previous.updated_at_ms;
                merged
            } else {
                result
            };
            if let Some(existing) = quotas
                .iter_mut()
                .find(|quota| quota.provider == merged.provider)
            {
                *existing = merged;
            } else {
                quotas.push(merged);
            }
        }
        if changed {
            sort_quotas(&mut quotas);
            signal.set(quotas);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_in_runtime(fut: impl std::future::Future<Output = ()> + 'static) {
        unsafe {
            std::env::set_var("NSH_PENO_NO_STATE", "1");
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let local = tokio::task::LocalSet::new();
        local.block_on(&runtime, fut);
    }

    #[test]
    fn quota_selection_follows_enabled_agents_and_filters_refreshes() {
        run_in_runtime(Box::pin(async {
            let store = Store::new();
            assert_eq!(store.quota_enabled_providers(), SUPPORTED_PROVIDERS);
            assert!(store.quotas_signal().get_untracked().is_empty());
            store.quota_account_found(ProviderKind::Claude);
            store.quota_account_found(ProviderKind::Codex);
            store.quotas_signal().update(|cards| {
                for card in cards {
                    card.status = QuotaStatus::Ready;
                }
            });

            store.set_agent_enabled(ProviderKind::Codex, false);
            assert!(
                !store
                    .quota_enabled_providers()
                    .contains(&ProviderKind::Codex)
            );
            assert!(
                !store
                    .quotas_signal()
                    .get_untracked()
                    .iter()
                    .any(|quota| quota.provider == ProviderKind::Codex)
            );
            store.request_quota_refresh(None);
            let pending = store.quota_refresh_pending_signal().get_untracked();
            assert!(pending.contains(&ProviderKind::Claude));
            assert!(!pending.contains(&ProviderKind::Codex));
            store.take_quota_refresh_pending();
            let cards = store.quotas_signal().get_untracked();
            assert_eq!(cards.len(), 1);
            assert_eq!(cards[0].provider, ProviderKind::Claude);
            assert_eq!(cards[0].status, QuotaStatus::Loading);

            store.set_quota_provider_enabled(ProviderKind::Codex, true);
            assert_eq!(store.quotas_signal().get_untracked(), cards);
            store.quota_account_found(ProviderKind::Codex);
            assert!(
                store
                    .quota_enabled_providers()
                    .contains(&ProviderKind::Codex)
            );
            assert!(
                store
                    .quotas_signal()
                    .get_untracked()
                    .iter()
                    .any(|quota| quota.provider == ProviderKind::Codex
                        && quota.status == QuotaStatus::Loading)
            );
            assert!(
                store
                    .quota_refresh_pending_signal()
                    .get_untracked()
                    .contains(&ProviderKind::Codex)
            );
            store.take_quota_refresh_pending();

            store.set_agent_enabled(ProviderKind::Claude, false);
            assert!(
                store
                    .quota_enabled_providers()
                    .contains(&ProviderKind::Claude),
                "explicit selection ignores later agent toggles"
            );

            store.set_quota_provider_enabled(ProviderKind::Claude, false);
            assert!(
                !store
                    .quota_enabled_providers()
                    .contains(&ProviderKind::Claude)
            );
            assert!(
                !store
                    .quotas_signal()
                    .get_untracked()
                    .iter()
                    .any(|quota| quota.provider == ProviderKind::Claude)
            );

            let mut codex = ProviderQuota::loading(ProviderKind::Codex);
            codex.status = QuotaStatus::Ready;
            store.apply_quota_results(vec![ProviderQuota::loading(ProviderKind::Claude), codex]);
            let quotas = store.quotas_signal().get_untracked();
            assert!(
                !quotas
                    .iter()
                    .any(|quota| quota.provider == ProviderKind::Claude)
            );
            assert!(
                quotas
                    .iter()
                    .any(|quota| quota.provider == ProviderKind::Codex
                        && quota.status == QuotaStatus::Ready)
            );

            for kind in store.quota_enabled_providers() {
                store.set_quota_provider_enabled(kind, false);
            }
            assert!(store.quota_enabled_providers().is_empty());
            assert!(store.quotas_signal().get_untracked().is_empty());
            store.request_quota_refresh(None);
            assert!(
                store
                    .quota_refresh_pending_signal()
                    .get_untracked()
                    .is_empty()
            );
        }));
    }

    #[test]
    fn explicit_selection_filters_unknown_and_unsupported_providers() {
        let agents = Vec::new();
        assert_eq!(
            effective_quota_providers(
                &agents,
                Some(&[ProviderKind::Pi, ProviderKind::Claude, ProviderKind::Claude])
            ),
            vec![ProviderKind::Claude]
        );
        assert!(effective_quota_providers(&agents, Some(&[])).is_empty());
        assert!(effective_quota_providers(&agents, None).is_empty());
    }
}
