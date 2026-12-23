//! Shared display labels for agent option ids.

use crate::agent::events::PermissionMode;
use crate::i18n::tr;


/// Human-readable label for a permission mode string; unknown values fall
/// back to the raw name.
pub(super) fn permission_label(mode: &str) -> String {
    match PermissionMode::from_name(mode) {
        Some(mode) => permission_mode_label(mode),
        None => mode.to_owned(),
    }
}

pub(super) fn permission_mode_label(mode: PermissionMode) -> String {
    match mode {
        PermissionMode::Ask => tr("Default permissions", "默认权限"),
        PermissionMode::AcceptEdits => tr("Auto accept edits", "允许编辑"),
        PermissionMode::Auto => tr("Auto-review", "自动审批"),
        PermissionMode::FullAccess => tr("Full access", "完全访问"),
    }
}

pub(super) fn permission_mode_description(mode: PermissionMode) -> String {
    match mode {
        PermissionMode::Ask => tr(
            "You approve actions when needed",
            "操作按需由你审批",
        ),
        PermissionMode::AcceptEdits => tr(
            "File edits are allowed directly; you approve other actions when needed",
            "文件编辑直接允许，其他操作按需由你审批",
        ),
        PermissionMode::Auto => tr(
            "The agent approves actions automatically; you confirm when needed",
            "由智能体自动审批操作，必要时由你确认",
        ),
        PermissionMode::FullAccess => tr(
            "Routine actions are allowed directly, including files outside the workspace and network commands",
            "常规操作直接允许，可访问工作区外文件和联网执行命令",
        ),
    }
}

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
