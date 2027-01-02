//! Thinking block labels.

use crate::state::ItemData;

pub(crate) fn thinking_label_for(item: &ItemData) -> String {
    match item {
        ItemData::Thinking {
            streaming,
            duration_ms,
            ..
        } => crate::i18n::process_labels().thinking(*streaming, *duration_ms),
        _ => String::new(),
    }
}
