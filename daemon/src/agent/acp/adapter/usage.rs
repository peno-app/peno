//! Shared ACP `usage_update` accounting for providers that report context size
//! per turn instead of in the model catalog.

use super::*;

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct TurnUsage {
    pub used: Option<u64>,
    pub window: Option<u64>,
    pub cost_usd: Option<f64>,
}

fn reports_usage_update(flavor: AcpFlavor) -> bool {
    matches!(
        flavor,
        AcpFlavor::OpenCode | AcpFlavor::Fx | AcpFlavor::CommandCode
    )
}

impl AcpAdapter {
    pub(super) fn record_usage_update(&mut self, update: &Value) {
        if !reports_usage_update(self.flavor) {
            return;
        }
        let mut usage = self.turn_usage.take().unwrap_or_default();
        if let Some(used) = update
            .get("used")
            .and_then(Value::as_u64)
            .filter(|used| *used > 0)
        {
            usage.used = Some(used);
        }
        if let Some(window) = update
            .get("size")
            .and_then(Value::as_u64)
            .filter(|size| *size > 0)
        {
            usage.window = Some(window);
        }
        if let Some(amount) = update.pointer("/cost/amount").and_then(Value::as_f64) {
            usage.cost_usd = Some(amount);
        }
        self.turn_usage = Some(usage);
    }

    pub(super) fn take_turn_usage(&mut self) -> Option<TurnUsage> {
        if reports_usage_update(self.flavor) {
            self.turn_usage.take()
        } else {
            None
        }
    }
}
