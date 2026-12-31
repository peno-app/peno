//! CodeBuddy provider quirks in ACP frames.

use super::*;
use crate::agent::events::ModelInfo;

impl AcpAdapter {
    /// CodeBuddy advertises its free and paid channels as separate model ids
    /// with the same display name (`hy4.1-flash` vs `hy4.1-flash-paid`). Keep
    /// both selectable but label the paid channel so pickers never show two
    /// identical rows.
    pub(super) fn normalize_model_names(&self, models: &mut [ModelInfo]) {
        if self.flavor != AcpFlavor::CodeBuddy {
            return;
        }
        for model in models {
            if model.id.ends_with("-paid") && !model.name.ends_with(" (Paid)") {
                model.name = format!("{} (Paid)", model.name);
            }
        }
    }
}
