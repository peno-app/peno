//! Shared display labels for agent option ids.

use crate::agent::events::PermissionMode;

/// Human-readable label for a permission mode string; unknown values fall
/// back to the raw name.
pub(super) fn permission_label(mode: &str) -> String {
    match PermissionMode::from_name(mode) {
        Some(mode) => permission_mode_label(mode),
        None => mode.to_owned(),
    }
}

pub(super) fn permission_mode_label(mode: PermissionMode) -> String {
    peno_chat_presentation::permission_mode_label(mode.as_str(), crate::i18n::chinese())
}

pub(super) fn permission_mode_description(mode: PermissionMode) -> String {
    peno_chat_presentation::permission_mode_description(mode.as_str(), crate::i18n::chinese())
}

/// Human-readable label for a provider reasoning-effort id. Unknown ids use
/// `fallback` (when non-empty) or the raw id.
pub(super) fn effort_label(id: &str, fallback: Option<&str>) -> String {
    peno_chat_presentation::effort_label(id, fallback, crate::i18n::chinese())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effort_labels_share_one_mapping() {
        assert_eq!(effort_label("off", None), "Off");
        assert_eq!(effort_label("none", None), "Off");
        assert_eq!(effort_label("disabled", None), "Off");
        assert_eq!(effort_label("enabled", None), "Default");
        assert_eq!(effort_label("xhigh", None), "Extra high");
        assert_eq!(effort_label("ultra", None), "Ultra");
        assert_eq!(effort_label("persistent", None), "Persistent");
        assert_eq!(effort_label("custom", None), "custom");
        assert_eq!(effort_label("custom", Some("Custom label")), "Custom label");
        assert_eq!(effort_label("custom", Some("")), "custom");
        assert_eq!(effort_label("high", Some("ignored")), "High");
    }
}
