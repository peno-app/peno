//! Quota state transitions on the daemon store.

use crate::agent::provider::ProviderKind;
use crate::compat::prelude::*;
use crate::quota::{ProviderQuota, QuotaError, QuotaStatus, SUPPORTED_PROVIDERS};

use super::Store;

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

    /// Queue a refresh for one provider, or all supported providers when
    /// `provider` is `None`. Requests for providers already queued or loading
    /// are coalesced.
    pub fn request_quota_refresh(&self, provider: Option<ProviderKind>) {
        let pending_signal = self.quota_refresh_pending_signal();
        let mut pending = pending_signal.get_untracked();
        let in_flight = self.quota_refresh_in_flight_signal().get_untracked();
        let quotas_signal = self.quotas_signal();
        let mut quotas = quotas_signal.get_untracked();
        let targets = match provider {
            Some(provider) => vec![provider],
            None => SUPPORTED_PROVIDERS.to_vec(),
        };
        let mut quotas_changed = false;
        let mut queued_any = false;
        for target in targets {
            let loading = quotas
                .iter()
                .any(|quota| quota.provider == target && quota.status == QuotaStatus::Loading);
            if loading || pending.contains(&target) || in_flight.contains(&target) {
                continue;
            }
            pending.push(target);
            queued_any = true;
            if let Some(card) = quotas.iter_mut().find(|quota| quota.provider == target) {
                card.status = QuotaStatus::Loading;
                card.error = None;
                card.retry_after_ms = None;
                quotas_changed = true;
            }
        }
        if provider.is_none() && quotas.is_empty() && queued_any {
            quotas = crate::quota::initial_cards();
            quotas_changed = true;
        }
        if quotas_changed {
            quotas_signal.set(quotas);
        }
        pending_signal.set(pending);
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

    pub fn finish_quota_refresh(&self) {
        self.quota_refresh_in_flight_signal().set(Vec::new());
    }

    /// Store refreshed cards, keeping the last successful numbers when a refresh fails.
    pub fn apply_quota_results(&self, results: Vec<ProviderQuota>) {
        if results.is_empty() {
            return;
        }
        let signal = self.quotas_signal();
        let mut quotas = signal.get_untracked();
        for result in results {
            if result.status == QuotaStatus::Error && result.error == Some(QuotaError::NotSignedIn)
            {
                quotas.retain(|quota| quota.provider != result.provider);
                continue;
            }
            let merged = if result.status == QuotaStatus::Error
                && let Some(previous) = quotas
                    .iter()
                    .find(|quota| quota.provider == result.provider)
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
        quotas.sort_by_key(|quota| {
            SUPPORTED_PROVIDERS
                .iter()
                .position(|provider| *provider == quota.provider)
                .unwrap_or(usize::MAX)
        });
        signal.set(quotas);
    }
}
