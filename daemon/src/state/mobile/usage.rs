//! Phone projection of provider subscription quota cards.

use peno_relay_probe::app::{
    MAX_FRAME_BYTES, ProviderQuota, QuotaError, QuotaStatus, QuotaWindow, Update, View,
};

use crate::agent::icons::provider_icon;
use crate::agent::provider::ProviderKind;
use crate::quota::{self, SUPPORTED_PROVIDERS};
use crate::state::Store;

use super::CAPABILITIES;

const MAX_FIELD_CHARS: usize = 120;

fn bounded(text: &str) -> String {
    text.chars().take(MAX_FIELD_CHARS).collect()
}

fn map_window(window: &quota::QuotaWindow) -> QuotaWindow {
    QuotaWindow {
        id: bounded(&window.id),
        label: window.label.as_deref().map(bounded),
        used_percent: window.used_percent,
        used: window.used,
        limit: window.limit,
        remaining: window.remaining,
        unit: window.unit.as_deref().map(bounded),
        resets_at_ms: window.resets_at_ms,
    }
}

fn map_error(error: &crate::quota::QuotaError) -> QuotaError {
    match error {
        crate::quota::QuotaError::NotSignedIn => QuotaError::NotSignedIn,
        crate::quota::QuotaError::Unauthorized => QuotaError::Unauthorized,
        crate::quota::QuotaError::NoSubscription => QuotaError::NoSubscription,
        crate::quota::QuotaError::UnsupportedPlan { plan_id } => QuotaError::UnsupportedPlan {
            plan_id: bounded(plan_id),
        },
        crate::quota::QuotaError::RateLimited { retry_after_ms } => QuotaError::RateLimited {
            retry_after_ms: *retry_after_ms,
        },
        crate::quota::QuotaError::Http { status } => QuotaError::Http { status: *status },
        crate::quota::QuotaError::Timeout => QuotaError::Timeout,
        crate::quota::QuotaError::Network => QuotaError::Network,
        crate::quota::QuotaError::InvalidResponse => QuotaError::InvalidResponse,
    }
}

fn map_quota(card: &crate::quota::ProviderQuota) -> ProviderQuota {
    ProviderQuota {
        provider: card.provider.as_str().to_owned(),
        account: card.account.as_deref().map(bounded),
        plan: card.plan.as_deref().map(bounded),
        status: match card.status {
            quota::QuotaStatus::Loading => QuotaStatus::Loading,
            quota::QuotaStatus::Ready => QuotaStatus::Ready,
            quota::QuotaStatus::Error => QuotaStatus::Error,
        },
        windows: card.windows.iter().map(map_window).collect(),
        error: card.error.as_ref().map(map_error),
        updated_at_ms: card.updated_at_ms,
        retry_after_ms: card.retry_after_ms,
    }
}

impl super::SharedWorkspace {
    pub(crate) fn usage_view(store: Store) -> View {
        view(store)
    }
}

pub(super) fn view(store: Store) -> View {
    let quotas: Vec<ProviderQuota> = store
        .quotas_signal()
        .with_untracked(|cards| cards.iter().map(map_quota).collect());
    let mut update = Update {
        reply: u64::MAX,
        view: View::Usage {
            quotas,
            provider_icons: Default::default(),
            capabilities: CAPABILITIES,
        },
    };
    let used = serde_json::to_vec(&update)
        .expect("serialize usage view")
        .len();
    let View::Usage {
        provider_icons,
        quotas,
        ..
    } = &mut update.view
    else {
        unreachable!()
    };
    let mut remaining = MAX_FRAME_BYTES.saturating_sub(used + r#","provider_icons":{}"#.len());
    for id in SUPPORTED_PROVIDERS {
        let key = id.as_str();
        if !quotas.iter().any(|quota| quota.provider == key) {
            continue;
        }
        let svg = provider_icon(*id);
        let cost = serde_json::to_vec(&(key, svg))
            .expect("serialize provider icon")
            .len();
        if cost <= remaining {
            remaining -= cost;
            provider_icons.insert(key.to_owned(), svg.to_owned());
        }
    }
    update.view
}

/// Resolve the optional provider argument of `refresh_quotas`.
pub(crate) fn provider_kind(id: Option<&str>) -> Result<Option<ProviderKind>, ()> {
    match id {
        None => Ok(None),
        Some(id) => ProviderKind::from_name(id)
            .filter(|kind| SUPPORTED_PROVIDERS.contains(kind))
            .map(Some)
            .ok_or(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quota::{FIVE_HOUR_WINDOW, QuotaStatus as DaemonStatus};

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
    fn usage_projection_maps_cards_and_rejects_unknown_refresh_providers() {
        run_in_runtime(Box::pin(async {
            usage_projection_body();
        }));
    }

    #[test]
    fn quotas_subscription_survives_refresh_and_unsubscribes_on_session_commands() {
        run_in_runtime(Box::pin(async {
            quotas_subscription_body();
        }));
    }

    fn usage_projection_body() {
        assert!(provider_kind(None).unwrap().is_none());
        assert_eq!(
            provider_kind(Some("claude")).unwrap(),
            Some(ProviderKind::Claude)
        );
        assert!(provider_kind(Some("pi")).is_err());
        assert!(provider_kind(Some("bogus")).is_err());

        let store = Store::new();
        store.apply_quota_results(vec![crate::quota::ProviderQuota {
            provider: ProviderKind::Claude,
            account: Some("a".repeat(200)),
            plan: Some("Max".into()),
            status: DaemonStatus::Ready,
            windows: vec![crate::quota::QuotaWindow {
                id: FIVE_HOUR_WINDOW.into(),
                label: None,
                used_percent: Some(72.0),
                used: None,
                limit: None,
                remaining: None,
                unit: None,
                resets_at_ms: Some(1_800_000_000_000),
            }],
            error: None,
            updated_at_ms: Some(1_799_999_000_000),
            retry_after_ms: None,
        }]);
        let View::Usage {
            quotas,
            provider_icons,
            capabilities,
        } = view(store)
        else {
            panic!("expected usage view");
        };
        assert!(capabilities.quotas);
        let claude = quotas.iter().find(|q| q.provider == "claude").unwrap();
        assert_eq!(claude.account.as_deref().map(str::len), Some(120));
        assert_eq!(claude.windows.len(), 1);
        assert_eq!(claude.windows[0].used_percent, Some(72.0));
        assert!(provider_icons.contains_key("claude"));
        let frame = serde_json::to_vec(&Update {
            reply: 1,
            view: View::Usage {
                quotas,
                provider_icons,
                capabilities,
            },
        })
        .unwrap();
        assert!(frame.len() <= MAX_FRAME_BYTES);
    }

    fn quotas_subscription_body() {
        let store = Store::new();
        store.add_workspace(std::path::PathBuf::from("/tmp/peno-usage-proj"));
        let mut host = super::super::SharedWorkspace::new(0);
        assert!(matches!(
            host.dispatch(store, peno_relay_probe::app::Command::Workspaces {}),
            View::Workspaces { .. }
        ));

        // Quota commands never disturb the directory or session subscription.
        assert!(matches!(
            host.dispatch(store, peno_relay_probe::app::Command::Quotas {}),
            View::Usage { .. }
        ));
        assert!(matches!(
            host.dispatch(
                store,
                peno_relay_probe::app::Command::RefreshQuotas {
                    provider: Some("claude".into()),
                },
            ),
            View::Usage { .. }
        ));
        assert!(matches!(host.snapshot(store), View::Workspaces { .. }));
        assert!(matches!(
            host.dispatch(
                store,
                peno_relay_probe::app::Command::RefreshQuotas {
                    provider: Some("not-a-provider".into()),
                }
            ),
            View::Error { .. }
        ));
        assert!(matches!(
            super::super::SharedWorkspace::usage_view(store),
            View::Usage { .. }
        ));
    }
}
