//! Shared display labels for agent option ids.

use crate::i18n::tr;

/// Human-readable label for a provider reasoning-effort id. Unknown ids use
/// `fallback` (when non-empty) or the raw id.
pub(super) fn effort_label(id: &str, fallback: Option<&str>) -> String {
    match id {
        "off" | "none" | "disabled" => tr("Off", "关闭"),
        "enabled" => tr("Default", "默认"),
        "minimal" => tr("Minimal", "极简"),
        "low" => tr("Low", "低"),
        "medium" => tr("Medium", "中"),
        "high" => tr("High", "高"),
        "xhigh" => tr("Extra high", "超高"),
        "max" => tr("Max", "最高"),
        "ultra" => tr("Ultra", "Ultra"),
        "persistent" => tr("Persistent", "Persistent"),
        _ => fallback
            .filter(|label| !label.is_empty())
            .unwrap_or(id)
            .to_owned(),
    }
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
