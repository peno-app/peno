//! Provider usage and quota snapshots.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::provider::ProviderKind;

/// How often quotas are refreshed in the background.
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(5 * 60);

/// Hard upper bound for one background refresh batch to report back before its
/// remaining `loading` cards are marked `timeout` and the slot is released.
/// Individual HTTP and CLI timeouts are 15s (18s worst case with keychain reads),
/// so a batch that exceeds this is considered stuck.
pub const REFRESH_TIMEOUT: Duration = Duration::from_secs(20);

pub const FIVE_HOUR_WINDOW: &str = "five_hour";
pub const WEEKLY_WINDOW: &str = "weekly";
pub const MONTHLY_WINDOW: &str = "monthly";
pub const CREDITS_WINDOW: &str = "credits";
pub const ADD_ON_CREDITS_WINDOW: &str = "add_on_credits";
pub const EXTRA_CREDITS_WINDOW: &str = "extra_credits";
pub const TOTAL_CREDITS_WINDOW: &str = "total_credits";
pub const PREPAID_CREDITS_WINDOW: &str = "prepaid_credits";
pub const SHARED_CREDITS_WINDOW: &str = "shared_credits";

/// Providers that can read subscription usage or balance from a local sign-in.
pub const SUPPORTED_PROVIDERS: &[ProviderKind] = &[
    ProviderKind::Claude,
    ProviderKind::Codex,
    ProviderKind::Qoder,
    ProviderKind::CodeBuddy,
    ProviderKind::Antigravity,
    ProviderKind::CommandCode,
    ProviderKind::OpenCode,
    ProviderKind::Dsh,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuotaStatus {
    #[default]
    Loading,
    Ready,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuotaWindow {
    pub id: String,
    #[serde(default)]
    pub label: Option<String>,
    /// Used share of the window, 0..=100.
    pub used_percent: Option<f64>,
    pub used: Option<f64>,
    pub limit: Option<f64>,
    pub remaining: Option<f64>,
    #[serde(default)]
    pub unit: Option<String>,
    pub resets_at_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum QuotaError {
    NotSignedIn,
    Unauthorized,
    NoSubscription,
    UnsupportedPlan { plan_id: String },
    RateLimited { retry_after_ms: Option<u64> },
    Http { status: u16 },
    Timeout,
    Network,
    InvalidResponse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderQuota {
    pub provider: ProviderKind,
    #[serde(default)]
    pub account: Option<String>,
    #[serde(default)]
    pub plan: Option<String>,
    #[serde(default)]
    pub status: QuotaStatus,
    #[serde(default)]
    pub windows: Vec<QuotaWindow>,
    #[serde(default)]
    pub error: Option<QuotaError>,
    #[serde(default)]
    pub updated_at_ms: Option<u64>,
    #[serde(default)]
    pub retry_after_ms: Option<u64>,
}

impl ProviderQuota {
    pub fn loading(provider: ProviderKind) -> Self {
        Self {
            provider,
            account: None,
            plan: None,
            status: QuotaStatus::Loading,
            windows: Vec::new(),
            error: None,
            updated_at_ms: None,
            retry_after_ms: None,
        }
    }

    pub fn error(provider: ProviderKind, error: QuotaError) -> Self {
        let retry_after_ms = match &error {
            QuotaError::RateLimited { retry_after_ms } => *retry_after_ms,
            _ => None,
        };
        Self {
            provider,
            account: None,
            plan: None,
            status: QuotaStatus::Error,
            windows: Vec::new(),
            error: Some(error),
            updated_at_ms: None,
            retry_after_ms,
        }
    }
}
