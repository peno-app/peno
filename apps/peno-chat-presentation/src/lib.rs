//! Presentation rules shared by the two chat clients, independent of UI state and transport.
mod i18n;
pub mod labels;
pub mod rules;
pub mod speech;

pub use i18n::{ProcessLabels, message_preview};
pub use labels::{
    FullAccessConfirmation, effort_label, full_access_confirmation, permission_mode_description,
    permission_mode_label,
};
use peno_protocol::app::ToolStatus;
pub use rules::fallback_model_effort;

/// Recent steps that remain visible when a live group is folded manually.
pub const PREVIEW_STEPS: usize = 2;

/// Half-open spans: only consecutive thinking/tool steps share a row.
pub fn row_spans(process: impl IntoIterator<Item = bool>) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut steps = process.into_iter().enumerate().peekable();
    while let Some((start, process)) = steps.next() {
        let mut end = start + 1;
        if process {
            while steps.next_if(|&(_, step)| step).is_some() {
                end += 1;
            }
        }
        spans.push((start, end));
    }
    spans
}

pub fn effective_open(fold: Option<bool>, active: bool, awaiting: bool) -> bool {
    awaiting || fold.unwrap_or(active)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolAction {
    Run,
    Read,
    Write,
    Edit,
    Search,
    Fetch,
    Delegate,
    Other,
}

pub fn tool_action(name: &str) -> ToolAction {
    let lower = name.trim().to_ascii_lowercase();
    match lower.rsplit("__").next().unwrap_or_default() {
        "bash" | "bashoutput" | "shell" | "exec_command" | "run_command" | "execute"
        | "terminal" | "command" | "cmd" | "run_terminal_cmd" | "shell_command"
        | "monitor_command" | "monitor_events" | "kill_shell" | "shell_tasks" | "bash_output" => {
            ToolAction::Run
        }
        "read"
        | "read_file"
        | "readfile"
        | "read_multiple_files"
        | "view"
        | "open_file"
        | "cat" => ToolAction::Read,
        "write" | "write_file" | "writefile" | "create_file" | "file_write" | "create" => {
            ToolAction::Write
        }
        "edit" | "edit_file" | "editfile" | "multiedit" | "multi_edit" | "str_replace"
        | "str_replace_editor" | "replace" | "apply_patch" | "patch" | "notebookedit"
        | "notebook_edit" => ToolAction::Edit,
        "glob" | "grep" | "search" | "websearch" | "web_search" | "find" | "ripgrep" | "ls"
        | "list" | "list_files" | "list_dir" | "list_directory" | "read_directory"
        | "search_files" => ToolAction::Search,
        "webfetch" | "web_fetch" | "fetch" | "http_get" | "browse" => ToolAction::Fetch,
        "task" | "agent" | "subagent" | "delegate" => ToolAction::Delegate,
        _ => ToolAction::Other,
    }
}

/// Excludes streaming prose and tool output so these do not invalidate the group summary.
#[derive(Clone, PartialEq)]
pub enum ProcessStep {
    Thinking {
        streaming: bool,
    },
    Tool {
        action: ToolAction,
        status: ToolStatus,
        label: String,
    },
}

impl ProcessStep {
    pub fn tool(name: &str, status: ToolStatus, label: impl FnOnce() -> String) -> Self {
        Self::Tool {
            action: tool_action(name),
            status,
            label: match status {
                ToolStatus::Done | ToolStatus::Denied => String::new(),
                _ => label(),
            },
        }
    }
}

#[derive(Default, Clone, PartialEq)]
pub struct ProcessStats {
    pub steps: usize,
    pub active: bool,
    pub awaiting: usize,
    pub failed: usize,
    pub first_failure: Option<String>,
    pub interrupted: usize,
    pub first_interrupted: Option<String>,
    pub current_action: Option<String>,
    pub read: usize,
    pub write: usize,
    pub edit: usize,
    pub run: usize,
    pub search: usize,
    pub fetch: usize,
    pub delegate: usize,
    pub other: usize,
}

impl ProcessStats {
    pub fn record(&mut self, step: ProcessStep, labels: ProcessLabels) {
        self.steps += 1;
        match step {
            ProcessStep::Thinking { streaming: true } => {
                self.active = true;
                self.current_action = Some(labels.thinking_progress().to_owned());
            }
            ProcessStep::Thinking { streaming: false } => {}
            ProcessStep::Tool {
                action,
                status,
                label,
            } => {
                match action {
                    ToolAction::Read => self.read += 1,
                    ToolAction::Write => self.write += 1,
                    ToolAction::Edit => self.edit += 1,
                    ToolAction::Run => self.run += 1,
                    ToolAction::Search => self.search += 1,
                    ToolAction::Fetch => self.fetch += 1,
                    ToolAction::Delegate => self.delegate += 1,
                    ToolAction::Other => self.other += 1,
                }
                match status {
                    ToolStatus::Running | ToolStatus::AwaitingPermission => {
                        self.active = true;
                        self.awaiting += usize::from(status == ToolStatus::AwaitingPermission);
                        self.current_action = Some(label);
                    }
                    ToolStatus::Failed => {
                        self.failed += 1;
                        self.first_failure.get_or_insert(label);
                    }
                    ToolStatus::Interrupted => {
                        self.interrupted += 1;
                        self.first_interrupted.get_or_insert(label);
                    }
                    ToolStatus::Done | ToolStatus::Denied => {}
                }
            }
        }
    }
}
