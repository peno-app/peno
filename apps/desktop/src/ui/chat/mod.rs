//! Data helpers for the chat timeline (the UI itself lives in TSX).

pub(crate) mod process;
pub(crate) mod thinking;
pub(crate) mod time;
pub(crate) mod tools;
pub(crate) mod welcome;

use std::path::Path;

use crate::agent::reducer::TurnSummary;

use crate::i18n::tr;
use crate::ui::format::{format_speed, format_tokens, format_tokens_exact};

pub(crate) fn turn_stats_line(summary: &TurnSummary) -> String {
    turn_stats_line_with(summary, format_tokens)
}

pub(crate) fn turn_stats_exact_line(summary: &TurnSummary) -> String {
    turn_stats_line_with(summary, format_tokens_exact)
}

fn turn_stats_line_with(summary: &TurnSummary, format_count: fn(u64) -> String) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(duration) = summary.duration_ms {
        parts.push(format!("{:.1}s", duration as f64 / 1000.0));
    }
    if let Some(turns) = summary.num_turns {
        parts.push(if turns == 1 {
            tr("1 turn", "1 轮")
        } else {
            format!("{turns} {}", tr("turns", "轮"))
        });
    }
    if let Some(cost) = summary.cost_usd {
        parts.push(format!("${cost:.3}"));
    }
    if let Some(tokens) = summary.output_tokens
        && tokens > 0
    {
        parts.push(format!(
            "{} {} tokens",
            tr("Output", "输出"),
            format_count(tokens)
        ));
    }
    if let Some(speed) = summary.speed_tps {
        parts.push(format_speed(speed));
    }
    parts.join(" · ")
}

/// Resolve a Markdown image `src`: URLs and data URIs pass through, local
/// paths become paths (relative ones against the session's working
/// directory).
pub(crate) fn markdown_resolve_image_src(src: &str, workspace: &Path) -> String {
    let trimmed = src.trim();
    if trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("data:")
        || trimmed.starts_with("asset:")
        || trimmed.starts_with("blob:")
    {
        return trimmed.to_owned();
    }
    if let Some(rest) = trimmed.strip_prefix("file://") {
        let rest = rest.strip_prefix("localhost").unwrap_or(rest);
        let mut out = Vec::with_capacity(rest.len());
        let bytes = rest.as_bytes();
        let mut index = 0;
        while index < bytes.len() {
            if bytes[index] == b'%'
                && index + 2 < bytes.len()
                && let Ok(hex) = std::str::from_utf8(&bytes[index + 1..index + 3])
                && let Ok(value) = u8::from_str_radix(hex, 16)
            {
                out.push(value);
                index += 3;
                continue;
            }
            out.push(bytes[index]);
            index += 1;
        }
        return String::from_utf8_lossy(&out).into_owned();
    }
    let path = Path::new(trimmed);
    if path.is_absolute() {
        trimmed.to_owned()
    } else {
        workspace.join(path).to_string_lossy().into_owned()
    }
}

/// Whether a fenced code block is a unified patch.
#[cfg(test)]
fn is_unified_patch(language: Option<&str>, code: &str) -> bool {
    matches!(language, Some("diff" | "patch"))
        && code.lines().any(|line| line.starts_with("--- "))
        && code.lines().any(|line| line.starts_with("+++ "))
        && code
            .lines()
            .any(|line| line.starts_with("@@ -") && line.contains(" @@"))
}

#[cfg(test)]
mod tests {
    use super::tools::tool_row_label;
    use super::*;
    use crate::agent::reducer::ToolStatus;
    use serde_json::json;

    #[test]
    fn tool_rows_use_verb_phrases_across_providers() {
        assert_eq!(
            tool_row_label(
                "Bash",
                &json!({"command": "pnpm --version"}),
                ToolStatus::Done
            ),
            "Ran pnpm --version"
        );
        assert_eq!(
            tool_row_label(
                "Bash",
                &json!({"command": "pnpm install --frozen-lockfile"}),
                ToolStatus::Failed
            ),
            "Failed to run pnpm install --frozen-lockfile"
        );
        assert_eq!(
            tool_row_label(
                "Read",
                &json!({"file_path": "src/lib.rs"}),
                ToolStatus::Done
            ),
            "Read src/lib.rs"
        );
        assert_eq!(
            tool_row_label("write", &json!({"path": "note.txt"}), ToolStatus::Done),
            "Wrote note.txt"
        );
        assert_eq!(
            tool_row_label(
                "shell",
                &json!({"command": "touch note.txt"}),
                ToolStatus::AwaitingPermission
            ),
            "Needs approval to run touch note.txt"
        );
        assert_eq!(
            tool_row_label(
                "exec_command",
                &json!({"cmd": ["ls", "-la"]}),
                ToolStatus::Done
            ),
            "Ran ls -la"
        );
        assert_eq!(
            tool_row_label(
                "Write",
                &json!({"file_path": "/example/project/note.txt"}),
                ToolStatus::AwaitingPermission
            ),
            "Needs approval to write /example/project/note.txt"
        );
        assert_eq!(
            tool_row_label("Edit", &json!({"file_path": "a.rs"}), ToolStatus::Denied),
            "Denied: edit a.rs"
        );
        assert_eq!(
            tool_row_label("WebSearch", &json!({"query": "rust"}), ToolStatus::Done),
            "Searched rust"
        );
        assert_eq!(
            tool_row_label(
                "WebFetch",
                &json!({"url": "https://example.com"}),
                ToolStatus::Done
            ),
            "Fetched https://example.com"
        );
        assert_eq!(
            tool_row_label(
                "apply_patch",
                &json!({"file_path": "a.rs"}),
                ToolStatus::Done
            ),
            "Edited a.rs"
        );
    }

    #[test]
    fn unknown_tools_keep_name_and_summary() {
        let label = tool_row_label(
            "custom_tool",
            &json!({"query": "hello"}),
            ToolStatus::Failed,
        );
        assert!(label.starts_with("Failed · custom_tool"), "{label}");
        assert!(label.contains("hello"), "{label}");
    }

    #[test]
    fn thought_duration_label_rounds_seconds() {
        let labels = crate::i18n::process_labels();
        assert_eq!(labels.thinking(false, Some(0)), "Thought for <1s");
        assert_eq!(labels.thinking(false, Some(4_600)), "Thought for 5s");
    }

    fn turn_summary(output_tokens: Option<u64>) -> TurnSummary {
        TurnSummary {
            subtype: "success".into(),
            is_error: false,
            cost_usd: None,
            duration_ms: None,
            num_turns: None,
            output_tokens,
            speed_tps: None,
            note: None,
        }
    }

    #[test]
    fn only_unified_diffs_use_the_patch_viewer() {
        let patch = "--- a/cache.rs\n+++ b/cache.rs\n@@ -1 +1 @@\n-old\n+new";
        assert!(is_unified_patch(Some("diff"), patch));
        assert!(is_unified_patch(Some("patch"), patch));
        assert!(!is_unified_patch(Some("text"), patch));
        assert!(!is_unified_patch(Some("diff"), "-old\n+new"));
    }

    #[test]
    fn turn_stats_compact_large_output_tokens() {
        assert_eq!(
            turn_stats_line(&turn_summary(Some(1_183_329))),
            "Output 1.2M tokens"
        );
    }

    #[test]
    fn turn_stats_tooltip_line_keeps_exact_output_tokens() {
        let mut summary = turn_summary(Some(1_183_329));
        summary.duration_ms = Some(12_340);
        summary.num_turns = Some(1);
        summary.cost_usd = Some(0.1234);
        summary.speed_tps = Some(45.24);
        assert_eq!(
            turn_stats_exact_line(&summary),
            "12.3s · 1 turn · $0.123 · Output 1,183,329 tokens · 45.2 tok/s"
        );
    }
}
