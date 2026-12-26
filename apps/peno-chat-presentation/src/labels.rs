//! Permission and reasoning-effort display labels shared by chat clients.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FullAccessConfirmation {
    pub title: &'static str,
    pub message: &'static str,
    pub confirm: &'static str,
}

pub fn permission_mode_label(mode: &str, chinese: bool) -> String {
    let (en, zh) = match mode {
        "ask" => ("Default permissions", "默认权限"),
        "accept-edits" => ("Auto accept edits", "允许编辑"),
        "auto" => ("Auto-review", "自动审批"),
        "full-access" => ("Full access", "完全访问"),
        other => return other.to_owned(),
    };
    if chinese { zh } else { en }.to_owned()
}

pub fn permission_mode_description(mode: &str, chinese: bool) -> String {
    let pair = match mode {
        "ask" => ("You approve actions when needed", "操作按需由你审批"),
        "accept-edits" => (
            "File edits are allowed directly; you approve other actions when needed",
            "文件编辑直接允许，其他操作按需由你审批",
        ),
        "auto" => (
            "The agent approves actions automatically; you confirm when needed",
            "由智能体自动审批操作，必要时由你确认",
        ),
        "full-access" => (
            "Routine actions are allowed directly, including files outside the workspace and network commands",
            "常规操作直接允许，可访问工作区外文件和联网执行命令",
        ),
        _ => return String::new(),
    };
    if chinese { pair.1 } else { pair.0 }.to_owned()
}

pub fn effort_label(id: &str, fallback: Option<&str>, chinese: bool) -> String {
    let pair = match id {
        "off" | "none" | "disabled" => Some(("Off", "关闭")),
        "enabled" => Some(("Default", "默认")),
        "minimal" => Some(("Minimal", "极简")),
        "low" => Some(("Low", "低")),
        "medium" => Some(("Medium", "中")),
        "high" => Some(("High", "高")),
        "xhigh" => Some(("Extra high", "超高")),
        "max" => Some(("Max", "最高")),
        "ultra" => Some(("Ultra", "Ultra")),
        "persistent" => Some(("Persistent", "持续")),
        _ => None,
    };
    if let Some((en, zh)) = pair {
        return if chinese { zh } else { en }.to_owned();
    }
    fallback
        .filter(|label| !label.is_empty())
        .unwrap_or(id)
        .to_owned()
}

pub fn full_access_confirmation(chinese: bool) -> FullAccessConfirmation {
    if chinese {
        FullAccessConfirmation {
            title: "开启完全访问？",
            message: "完全访问将允许智能体直接运行工具和修改文件，不再弹出审批。请仅在信任的任务中开启。",
            confirm: "开启完全访问",
        }
    } else {
        FullAccessConfirmation {
            title: "Enable Full access?",
            message: "Full access lets the agent run tools and change files without asking for approval. Only use it for trusted tasks.",
            confirm: "Enable Full access",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_labels_match_desktop_strings_in_both_locales() {
        let cases = [
            ("ask", "Default permissions", "默认权限"),
            ("accept-edits", "Auto accept edits", "允许编辑"),
            ("auto", "Auto-review", "自动审批"),
            ("full-access", "Full access", "完全访问"),
        ];
        for (id, en, zh) in cases {
            assert_eq!(permission_mode_label(id, false), en);
            assert_eq!(permission_mode_label(id, true), zh);
        }
        assert_eq!(permission_mode_label("custom-mode", true), "custom-mode");
        assert_eq!(
            permission_mode_description("full-access", true),
            "常规操作直接允许，可访问工作区外文件和联网执行命令"
        );
    }

    #[test]
    fn effort_labels_localize_persistent_and_fall_back() {
        assert_eq!(effort_label("persistent", None, false), "Persistent");
        assert_eq!(effort_label("persistent", None, true), "持续");
        assert_eq!(effort_label("ultra", None, true), "Ultra");
        assert_eq!(effort_label("off", None, true), "关闭");
        assert_eq!(effort_label("xhigh", None, true), "超高");
        assert_eq!(effort_label("custom", Some("Custom"), true), "Custom");
        assert_eq!(effort_label("custom", Some(""), true), "custom");
    }

    #[test]
    fn full_access_confirmation_is_shared_and_consistent() {
        let en = full_access_confirmation(false);
        assert_eq!(en.title, "Enable Full access?");
        assert_eq!(
            en.message,
            "Full access lets the agent run tools and change files without asking for approval. Only use it for trusted tasks."
        );
        assert_eq!(en.confirm, "Enable Full access");
        let zh = full_access_confirmation(true);
        assert_eq!(zh.title, "开启完全访问？");
        assert_eq!(
            zh.message,
            "完全访问将允许智能体直接运行工具和修改文件，不再弹出审批。请仅在信任的任务中开启。"
        );
        assert_eq!(zh.confirm, "开启完全访问");
        assert_ne!(en.message, zh.message);
    }
}
