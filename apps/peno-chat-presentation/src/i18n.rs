use super::{ProcessStats, ToolAction, ToolStatus, tool_action};

fn single_line(text: &str, limit: usize) -> String {
    let mut chars = text
        .split_whitespace()
        .flat_map(|word| std::iter::once(' ').chain(word.chars()))
        .skip(1);
    let mut header: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        header.push('…');
    }
    header
}

/// Use the same bounded subtitle for host snapshots and conversations read on the phone.
pub fn message_preview(text: &str) -> Option<String> {
    let preview = single_line(text, 80);
    (!preview.is_empty()).then_some(preview)
}

/// Bound only the label, never the selectable action in the expanded card.
fn tool_header(action: &str) -> String {
    let header = single_line(action, 160);
    match header.as_str() {
        "{}" | "null" | "[]" => String::new(),
        _ => header,
    }
}

/// Each client resolves its own locale at the point of display.
#[derive(Clone, Copy)]
pub struct ProcessLabels {
    pub chinese: bool,
}

impl ProcessLabels {
    fn tr(self, en: &'static str, zh: &'static str) -> &'static str {
        if self.chinese { zh } else { en }
    }

    pub fn thinking_progress(self) -> &'static str {
        self.tr("Thinking…", "正在思考…")
    }

    pub fn thinking(self, streaming: bool, duration_ms: Option<u64>) -> String {
        if streaming {
            return self.tr("Thinking", "正在思考").to_owned();
        }
        match duration_ms {
            None => self.tr("Thought process", "思考过程").to_owned(),
            Some(0..1000) => self.tr("Thought for <1s", "思考了不到 1 秒").to_owned(),
            Some(ms) => {
                let seconds = (ms as f64 / 1000.).round() as u64;
                if self.chinese {
                    format!("思考了 {seconds} 秒")
                } else {
                    format!("Thought for {seconds}s")
                }
            }
        }
    }

    pub fn tool_status(self, status: ToolStatus) -> &'static str {
        match status {
            ToolStatus::Running => self.tr("Running", "运行中"),
            ToolStatus::AwaitingPermission => self.tr("Awaiting approval", "等待审批"),
            ToolStatus::Denied => self.tr("Denied", "已拒绝"),
            ToolStatus::Done => self.tr("Done", "已完成"),
            ToolStatus::Failed => self.tr("Failed", "失败"),
            ToolStatus::Interrupted => self.tr("Interrupted", "已中断"),
        }
    }

    pub fn tool(self, name: &str, action: &str, status: ToolStatus) -> String {
        let summary = tool_header(action);
        let (base, done, running, zh) = match tool_action(name) {
            ToolAction::Run => ("run", "Ran", "Running", "运行"),
            ToolAction::Read => ("read", "Read", "Reading", "读取"),
            ToolAction::Write => ("write", "Wrote", "Writing", "写入"),
            ToolAction::Edit => ("edit", "Edited", "Editing", "编辑"),
            ToolAction::Search => ("search", "Searched", "Searching", "搜索"),
            ToolAction::Fetch => ("fetch", "Fetched", "Fetching", "获取"),
            ToolAction::Delegate => ("delegate", "Delegated", "Delegating", "委派"),
            ToolAction::Other => {
                let mut label = name.trim().to_owned();
                if !summary.is_empty() {
                    label.push_str(" · ");
                    label.push_str(&summary);
                }
                let prefix = match status {
                    ToolStatus::Done | ToolStatus::Running => return label,
                    ToolStatus::AwaitingPermission => self.tr("Needs approval", "等待审批"),
                    _ => self.tool_status(status),
                };
                return format!("{prefix} · {label}");
            }
        };
        let verb = if self.chinese {
            match status {
                ToolStatus::Done => format!("已{zh}"),
                ToolStatus::Running => format!("正在{zh}"),
                ToolStatus::Failed if summary.is_empty() => return format!("{zh}失败"),
                ToolStatus::Failed => return format!("{zh}失败：{summary}"),
                _ => format!("{}：{zh}", self.tool_status(status)),
            }
        } else {
            match status {
                ToolStatus::Done => done.to_owned(),
                ToolStatus::Running => running.to_owned(),
                ToolStatus::Failed => format!("Failed to {base}"),
                ToolStatus::AwaitingPermission => format!("Needs approval to {base}"),
                ToolStatus::Denied | ToolStatus::Interrupted => {
                    format!("{}: {base}", self.tool_status(status))
                }
            }
        };
        if summary.is_empty() {
            verb
        } else {
            format!("{verb} {summary}")
        }
    }

    pub fn group_title(self, stats: &ProcessStats) -> String {
        let steps = self.count(stats.steps, "step", "steps", "步");
        if stats.awaiting > 0 {
            format!("{} · {steps}", self.tr("Awaiting approval", "等待审批"))
        } else if stats.active {
            format!("{} · {steps}", self.tr("Working", "正在处理"))
        } else {
            format!("{} {steps}", self.tr("Processed", "已处理"))
        }
    }

    fn count(self, n: usize, one: &str, many: &str, zh: &str) -> String {
        let word = if self.chinese {
            zh
        } else if n == 1 {
            one
        } else {
            many
        };
        format!("{n} {word}")
    }

    pub fn group_detail(self, stats: &ProcessStats, elapsed: Option<u64>) -> String {
        let mut parts = Vec::new();
        // Keep problems visible even when later steps are running.
        for (count, first, status) in [
            (
                stats.failed,
                &stats.first_failure,
                self.tr("failed", "项失败"),
            ),
            (
                stats.interrupted,
                &stats.first_interrupted,
                self.tr("interrupted", "项中断"),
            ),
        ] {
            if count > 0 {
                let mut problem = format!("{count} {status}");
                if let Some(first) = first {
                    problem.push_str(self.tr(": ", "："));
                    problem.push_str(first);
                }
                parts.push(problem);
            }
        }
        if stats.active
            && let Some(action) = &stats.current_action
        {
            parts.push(action.clone());
        }
        if let Some(seconds) = elapsed {
            parts.push(match (self.chinese, seconds) {
                (_, 0) => self.tr("<1s", "不足 1 秒").to_owned(),
                (true, _) => format!("{seconds} 秒"),
                (false, _) => format!("{seconds}s"),
            });
        }
        if !stats.active || stats.current_action.is_none() {
            for (count, one, many, zh) in [
                (stats.read, "read", "reads", "读取"),
                (stats.write, "write", "writes", "写入"),
                (stats.edit, "edit", "edits", "编辑"),
                (stats.run, "run", "runs", "运行"),
                (stats.search, "search", "searches", "搜索"),
                (stats.fetch, "fetch", "fetches", "获取"),
                (stats.delegate, "delegate", "delegates", "委派"),
                (stats.other, "other", "others", "其他"),
            ] {
                if count > 0 {
                    parts.push(if self.chinese {
                        format!("{zh} {count}")
                    } else {
                        self.count(count, one, many, zh)
                    });
                }
            }
        }
        parts.join(" · ")
    }
}
