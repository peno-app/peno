//! Quota state transitions on the daemon store.

use crate::compat::prelude::*;
use crate::quota::{ProviderQuota, QuotaError, QuotaStatus, SUPPORTED_PROVIDERS};

use super::Store;

impl Store {
    pub fn quotas_signal(&self) -> Signal<Vec<ProviderQuota>> {
        self.inner.with(|inner| inner.quotas)
    }

    pub fn quota_refresh_request_signal(&self) -> Signal<u64> {
        self.inner.with(|inner| inner.quota_refresh_request)
    }

    pub fn request_quota_refresh(&self) {
        let signal = self.quota_refresh_request_signal();
        signal.set(signal.get_untracked().wrapping_add(1));
    }

    /// Mark the cards as refreshing while keeping the last known numbers.
    pub fn begin_quota_refresh(&self) {
        let signal = self.quotas_signal();
        let mut quotas = signal.get_untracked();
        if quotas.is_empty() {
            quotas = crate::quota::initial_cards();
        }
        for quota in &mut quotas {
            quota.status = QuotaStatus::Loading;
            quota.error = None;
            quota.retry_after_ms = None;
        }
        signal.set(quotas);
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
