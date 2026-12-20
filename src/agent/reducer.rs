//! Event stream -> timeline (pure data, unit-testable).
//!
//! [`Reducer`] consumes [`Event`]s and emits [`Change`]s: the reactive UI layer applies
//! them to fine-grained signals (see `state`), while tests use [`Timeline`] to apply
//! changes to a plain `Vec<Item>` and assert on it.

use std::collections::HashMap;

use serde_json::Value;

use super::protocol::{
    ContentBlock, Delta, Event, PermissionRequest, StreamEvent, TurnResult, Usage,
};

pub type ItemId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolStatus {
    /// Initiated, no result yet (auto-allowed tools start in this state).
    Running,
    /// Waiting for user approval.
    AwaitingPermission,
    /// Denied by the user.
    Denied,
    /// Completed successfully.
    Done,
    /// Execution failed (`is_error`).
    Failed,
}

impl ToolStatus {
    pub fn is_terminal(self) -> bool {
        matches!(self, ToolStatus::Done | ToolStatus::Failed | ToolStatus::Denied)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolItem {
    pub tool_use_id: String,
    pub name: String,
    pub input: Value,
    pub status: ToolStatus,
    pub result: Option<String>,
    pub is_error: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeTone {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TurnSummary {
    pub subtype: String,
    pub is_error: bool,
    pub cost_usd: Option<f64>,
    pub duration_ms: Option<u64>,
    pub num_turns: Option<u64>,
    /// One-line note for the user (interrupted, error, ...).
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    User {
        id: ItemId,
        text: String,
    },
    Assistant {
        id: ItemId,
        text: String,
        streaming: bool,
    },
    Thinking {
        id: ItemId,
        text: String,
        streaming: bool,
    },
    Tool {
        id: ItemId,
        tool: ToolItem,
    },
    Notice {
        id: ItemId,
        text: String,
        tone: NoticeTone,
    },
    TurnResult {
        id: ItemId,
        summary: TurnSummary,
    },
}

impl Item {
    pub fn id(&self) -> ItemId {
        match self {
            Item::User { id, .. }
            | Item::Assistant { id, .. }
            | Item::Thinking { id, .. }
            | Item::Tool { id, .. }
            | Item::Notice { id, .. }
            | Item::TurnResult { id, .. } => *id,
        }
    }
}

/// A partial update to one item (the reactive layer applies it to signals).
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Append a new item to the end of the timeline.
    Append(Item),
    /// Append a text delta (Assistant / Thinking).
    AppendText { id: ItemId, text: String },
    /// Replace with the full text and end streaming (Assistant / Thinking).
    FinalizeText { id: ItemId, text: String },
    /// Only stop the streaming flag (e.g. when the user stops the turn).
    StopStreaming { id: ItemId },
    /// Update a tool item's status/result.
    Tool {
        id: ItemId,
        status: ToolStatus,
        result: Option<String>,
        is_error: bool,
    },
}

/// Apply changes to a plain `Vec<Item>` (for tests and history replay).
#[derive(Debug, Default, Clone)]
pub struct Timeline {
    pub items: Vec<Item>,
}

impl Timeline {
    pub fn apply(&mut self, changes: &[Change]) {
        for change in changes {
            match change {
                Change::Append(item) => self.items.push(item.clone()),
                Change::AppendText { id, text } => {
                    if let Some(item) = self.items.iter_mut().find(|i| i.id() == *id) {
                        match item {
                            Item::Assistant { text: existing, .. }
                            | Item::Thinking { text: existing, .. } => existing.push_str(text),
                            _ => {}
                        }
                    }
                }
                Change::FinalizeText { id, text } => {
                    if let Some(item) = self.items.iter_mut().find(|i| i.id() == *id) {
                        match item {
                            Item::Assistant {
                                text: existing,
                                streaming,
                                ..
                            }
                            | Item::Thinking {
                                text: existing,
                                streaming,
                                ..
                            } => {
                                *existing = text.clone();
                                *streaming = false;
                            }
                            _ => {}
                        }
                    }
                }
                Change::StopStreaming { id } => {
                    if let Some(item) = self.items.iter_mut().find(|i| i.id() == *id) {
                        match item {
                            Item::Assistant { streaming, .. } | Item::Thinking { streaming, .. } => {
                                *streaming = false
                            }
                            _ => {}
                        }
                    }
                }
                Change::Tool {
                    id,
                    status,
                    result,
                    is_error,
                } => {
                    if let Some(Item::Tool { tool, .. }) =
                        self.items.iter_mut().find(|i| i.id() == *id)
                    {
                        tool.status = *status;
                        if result.is_some() {
                            tool.result = result.clone();
                        }
                        tool.is_error = *is_error;
                    }
                }
            }
        }
    }

    pub fn append_user(&mut self, text: &str, next_id: impl FnOnce() -> ItemId) {
        let id = next_id();
        self.items.push(Item::User {
            id,
            text: text.to_owned(),
        });
    }
}

#[derive(Debug, Clone)]
enum BlockTrack {
    Text { item: Option<ItemId>, finalized: bool },
    Thinking { item: Option<ItemId>, finalized: bool },
    ToolUse,
    Other,
}

#[derive(Debug, Default)]
struct MessageContext {
    message_id: Option<String>,
    blocks: HashMap<usize, BlockTrack>,
}

/// Reducer: tracks streaming state and translates protocol events into timeline changes.
#[derive(Debug, Default)]
pub struct Reducer {
    next_id: ItemId,
    claude_session_id: Option<String>,
    model: Option<String>,
    cwd: Option<String>,
    /// Usage from the most recent `result`.
    pub usage: Usage,
    /// Tool items: `tool_use_id` -> item id.
    tools: HashMap<String, ItemId>,
    /// Pending permission requests: `request_id` -> item id.
    permissions: HashMap<String, ItemId>,
    /// All tool items not yet in a terminal state, for wrapping up on stop.
    open_tools: Vec<ItemId>,
    message: MessageContext,
    /// Text/thinking items still streaming.
    streaming: Vec<ItemId>,
}

impl Reducer {
    pub fn new() -> Self {
        Self::default()
    }

    fn alloc(&mut self) -> ItemId {
        self.next_id += 1;
        self.next_id
    }

    /// Record the CLI session id when restoring a history session.
    pub fn set_claude_session_id(&mut self, id: impl Into<String>) {
        self.claude_session_id = Some(id.into());
    }

    pub fn claude_session_id(&self) -> Option<&str> {
        self.claude_session_id.as_deref()
    }

    pub fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }

    pub fn cwd(&self) -> Option<&str> {
        self.cwd.as_deref()
    }

    /// The user sent a message: show it immediately.
    pub fn user_message(&mut self, text: &str) -> Vec<Change> {
        let id = self.alloc();
        vec![Change::Append(Item::User {
            id,
            text: text.to_owned(),
        })]
    }

    /// A system notice (process exit, spawn failure, permission denied, ...).
    pub fn notice(&mut self, text: impl Into<String>, tone: NoticeTone) -> Vec<Change> {
        let id = self.alloc();
        vec![Change::Append(Item::Notice {
            id,
            text: text.into(),
            tone,
        })]
    }

    /// Restored session: insert a history message directly (not streaming).
    pub fn history_assistant_text(&mut self, text: String) -> Vec<Change> {
        let id = self.alloc();
        vec![Change::Append(Item::Assistant {
            id,
            text,
            streaming: false,
        })]
    }

    pub fn history_thinking(&mut self, text: String) -> Vec<Change> {
        let id = self.alloc();
        vec![Change::Append(Item::Thinking {
            id,
            text,
            streaming: false,
        })]
    }

    pub fn history_tool(&mut self, tool_use_id: String, name: String, input: Value) -> Vec<Change> {
        if let Some(existing) = self.tools.get(&tool_use_id) {
            let id = *existing;
            return vec![Change::Tool {
                id,
                status: ToolStatus::Running,
                result: None,
                is_error: false,
            }];
        }
        let id = self.alloc();
        self.tools.insert(tool_use_id.clone(), id);
        self.open_tools.push(id);
        vec![Change::Append(Item::Tool {
            id,
            tool: ToolItem {
                tool_use_id,
                name,
                input,
                status: ToolStatus::Running,
                result: None,
                is_error: false,
            },
        })]
    }

    /// The user decided on a permission request (allow / deny).
    pub fn permission_decision(&mut self, request_id: &str, allow: bool) -> Vec<Change> {
        let Some(id) = self.permissions.remove(request_id) else {
            return Vec::new();
        };
        let status = if allow {
            ToolStatus::Running
        } else {
            ToolStatus::Denied
        };
        let result = None;
        if status.is_terminal() {
            self.open_tools.retain(|t| *t != id);
        }
        vec![Change::Tool {
            id,
            status,
            result,
            is_error: false,
        }]
    }

    /// The user stopped the current turn: end all streaming items and mark pending permissions denied.
    pub fn stop(&mut self) -> Vec<Change> {
        let mut changes = Vec::new();
        for id in self.streaming.drain(..) {
            changes.push(Change::StopStreaming { id });
        }
        for (_, id) in self.permissions.drain() {
            changes.push(Change::Tool {
                id,
                status: ToolStatus::Denied,
                result: Some("已停止".to_owned()),
                is_error: true,
            });
        }
        for id in self.open_tools.clone() {
            changes.push(Change::Tool {
                id,
                status: ToolStatus::Denied,
                result: Some("已停止".to_owned()),
                is_error: true,
            });
        }
        self.open_tools.clear();
        self.message = MessageContext::default();
        changes
    }

    pub fn apply(&mut self, event: Event) -> Vec<Change> {
        match event {
            Event::Init {
                session_id,
                model,
                cwd,
                ..
            } => {
                if session_id.is_some() {
                    self.claude_session_id = session_id;
                }
                if model.is_some() {
                    self.model = model;
                }
                if cwd.is_some() {
                    self.cwd = cwd;
                }
                Vec::new()
            }
            Event::Status { .. } | Event::SystemOther { .. } => Vec::new(),
            Event::PermissionDenied {
                tool_name,
                message,
            } => {
                let id = self.alloc();
                let name = tool_name.unwrap_or_else(|| "工具".to_owned());
                let text = match message {
                    Some(message) if !message.is_empty() => {
                        format!("{name} 未获授权，已被 Claude Code 拒绝：{message}")
                    }
                    _ => format!("{name} 未获授权，已被 Claude Code 拒绝"),
                };
                vec![Change::Append(Item::Notice {
                    id,
                    text,
                    tone: NoticeTone::Warning,
                })]
            }
            Event::Stream(stream) => self.apply_stream(stream),
            Event::Assistant {
                message_id,
                blocks,
                ..
            } => self.apply_assistant(message_id, blocks),
            Event::ToolResult {
                tool_use_id,
                content,
                is_error,
                ..
            } => {
                let Some(id) = self.tools.get(&tool_use_id).copied() else {
                    return Vec::new();
                };
                self.open_tools.retain(|t| *t != id);
                let status = if is_error {
                    ToolStatus::Failed
                } else {
                    ToolStatus::Done
                };
                vec![Change::Tool {
                    id,
                    status,
                    result: Some(content),
                    is_error,
                }]
            }
            Event::CanUseTool(request) => self.apply_permission(request),
            Event::ControlResponse { .. } => Vec::new(),
            Event::Result(result) => self.apply_result(result),
            Event::Unknown => Vec::new(),
        }
    }

    fn apply_stream(&mut self, event: StreamEvent) -> Vec<Change> {
        match event {
            StreamEvent::MessageStart { id, model } => {
                self.message = MessageContext {
                    message_id: id,
                    blocks: HashMap::new(),
                };
                if model.is_some() && self.model.is_none() {
                    self.model = model;
                }
                Vec::new()
            }
            StreamEvent::ContentBlockStart { index, block } => match block {
                ContentBlock::Text { .. } => {
                    let id = self.alloc();
                    self.streaming.push(id);
                    self.message.blocks.insert(
                        index,
                        BlockTrack::Text {
                            item: Some(id),
                            finalized: false,
                        },
                    );
                    vec![Change::Append(Item::Assistant {
                        id,
                        text: String::new(),
                        streaming: true,
                    })]
                }
                ContentBlock::Thinking { .. } => {
                    let id = self.alloc();
                    self.streaming.push(id);
                    self.message.blocks.insert(
                        index,
                        BlockTrack::Thinking {
                            item: Some(id),
                            finalized: false,
                        },
                    );
                    vec![Change::Append(Item::Thinking {
                        id,
                        text: String::new(),
                        streaming: true,
                    })]
                }
                ContentBlock::ToolUse { .. } => {
                    self.message.blocks.insert(index, BlockTrack::ToolUse);
                    Vec::new()
                }
                ContentBlock::Other { .. } => {
                    self.message.blocks.insert(index, BlockTrack::Other);
                    Vec::new()
                }
            },
            StreamEvent::ContentBlockDelta { index, delta } => match delta {
                Delta::Text(text) => {
                    let Some(BlockTrack::Text { item: Some(id), .. }) =
                        self.message.blocks.get(&index)
                    else {
                        return Vec::new();
                    };
                    if text.is_empty() {
                        return Vec::new();
                    }
                    vec![Change::AppendText { id: *id, text }]
                }
                Delta::Thinking(text) => {
                    let Some(BlockTrack::Thinking { item: Some(id), .. }) =
                        self.message.blocks.get(&index)
                    else {
                        return Vec::new();
                    };
                    if text.is_empty() {
                        return Vec::new();
                    }
                    vec![Change::AppendText { id: *id, text }]
                }
                Delta::InputJson(_) | Delta::Other => Vec::new(),
            },
            StreamEvent::ContentBlockStop { .. }
            | StreamEvent::MessageDelta { .. }
            | StreamEvent::MessageStop
            | StreamEvent::Other => Vec::new(),
        }
    }

    fn apply_assistant(
        &mut self,
        message_id: Option<String>,
        blocks: Vec<ContentBlock>,
    ) -> Vec<Change> {
        if let Some(id) = &message_id {
            if self.message.message_id.is_none() {
                self.message.message_id = Some(id.clone());
            }
        }
        let mut changes = Vec::new();
        for block in blocks {
            match block {
                ContentBlock::Text { text } => changes.push(self.finish_text_block(text)),
                ContentBlock::Thinking { thinking } => {
                    changes.push(self.finish_thinking_block(thinking))
                }
                ContentBlock::ToolUse { id, name, input } => {
                    if let Some(existing) = self.tools.get(&id).copied() {
                        changes.push(Change::Tool {
                            id: existing,
                            status: ToolStatus::Running,
                            result: None,
                            is_error: false,
                        });
                    } else {
                        let item_id = self.alloc();
                        self.tools.insert(id.clone(), item_id);
                        self.open_tools.push(item_id);
                        changes.push(Change::Append(Item::Tool {
                            id: item_id,
                            tool: ToolItem {
                                tool_use_id: id,
                                name,
                                input,
                                status: ToolStatus::Running,
                                result: None,
                                is_error: false,
                            },
                        }));
                    }
                }
                ContentBlock::Other { .. } => {}
            }
        }
        changes
    }

    /// A complete assistant text block arrived: replace the matching streaming item, or create one.
    fn finish_text_block(&mut self, text: String) -> Change {
        let index = self.message.blocks.iter().find_map(|(index, track)| {
            matches!(track, BlockTrack::Text { finalized: false, .. }).then_some(*index)
        });
        let Some(index) = index else {
            let id = self.alloc();
            return Change::Append(Item::Assistant {
                id,
                text,
                streaming: false,
            });
        };
        let existing = match self.message.blocks.get_mut(&index) {
            Some(BlockTrack::Text { item, finalized }) => {
                *finalized = true;
                *item
            }
            _ => None,
        };
        match existing {
            Some(id) => {
                self.streaming.retain(|s| *s != id);
                Change::FinalizeText { id, text }
            }
            None => {
                let id = self.alloc();
                if let Some(BlockTrack::Text { item, .. }) = self.message.blocks.get_mut(&index) {
                    *item = Some(id);
                }
                Change::Append(Item::Assistant {
                    id,
                    text,
                    streaming: false,
                })
            }
        }
    }

    fn finish_thinking_block(&mut self, text: String) -> Change {
        let index = self.message.blocks.iter().find_map(|(index, track)| {
            matches!(track, BlockTrack::Thinking { finalized: false, .. }).then_some(*index)
        });
        let Some(index) = index else {
            let id = self.alloc();
            return Change::Append(Item::Thinking {
                id,
                text,
                streaming: false,
            });
        };
        let existing = match self.message.blocks.get_mut(&index) {
            Some(BlockTrack::Thinking { item, finalized }) => {
                *finalized = true;
                *item
            }
            _ => None,
        };
        match existing {
            Some(id) => {
                self.streaming.retain(|s| *s != id);
                Change::FinalizeText { id, text }
            }
            None => {
                let id = self.alloc();
                if let Some(BlockTrack::Thinking { item, .. }) = self.message.blocks.get_mut(&index)
                {
                    *item = Some(id);
                }
                Change::Append(Item::Thinking {
                    id,
                    text,
                    streaming: false,
                })
            }
        }
    }

    fn apply_permission(&mut self, request: PermissionRequest) -> Vec<Change> {
        let PermissionRequest {
            request_id,
            tool_name,
            input,
            tool_use_id,
            ..
        } = request;
        // Prefer the existing tool card found by tool_use_id; otherwise create one keyed by tool_use_id (or request id).
        let key = tool_use_id.clone().unwrap_or_else(|| request_id.clone());
        let (id, created) = match self.tools.get(&key).copied() {
            Some(id) => (id, None),
            None => {
                let id = self.alloc();
                self.tools.insert(key.clone(), id);
                self.open_tools.push(id);
                let item = Item::Tool {
                    id,
                    tool: ToolItem {
                        tool_use_id: key.clone(),
                        name: tool_name,
                        input,
                        status: ToolStatus::AwaitingPermission,
                        result: None,
                        is_error: false,
                    },
                };
                (id, Some(item))
            }
        };
        self.permissions.insert(request_id, id);
        match created {
            Some(item) => vec![Change::Append(item)],
            None => vec![Change::Tool {
                id,
                status: ToolStatus::AwaitingPermission,
                result: None,
                is_error: false,
            }],
        }
    }

    fn apply_result(&mut self, result: TurnResult) -> Vec<Change> {
        let mut changes = Vec::new();
        for id in self.streaming.drain(..) {
            changes.push(Change::StopStreaming { id });
        }
        // Permission requests still pending at the end of a turn are marked denied.
        for (_, id) in self.permissions.drain() {
            changes.push(Change::Tool {
                id,
                status: ToolStatus::Denied,
                result: Some("回合已结束".to_owned()),
                is_error: true,
            });
        }
        self.open_tools.clear();
        self.message = MessageContext::default();
        if result.session_id.is_some() {
            self.claude_session_id = result.session_id.clone();
        }
        self.usage = result.usage;
        let note = if result.subtype == "error_during_execution" {
            Some("已停止".to_owned())
        } else if result.is_error {
            let detail = result.result_text.trim();
            Some(if detail.is_empty() {
                "执行出错".to_owned()
            } else {
                truncate_chars(detail, 300)
            })
        } else {
            None
        };
        let id = self.alloc();
        changes.push(Change::Append(Item::TurnResult {
            id,
            summary: TurnSummary {
                subtype: result.subtype,
                is_error: result.is_error,
                cost_usd: result.total_cost_usd,
                duration_ms: result.duration_ms,
                num_turns: result.num_turns,
                note,
            },
        }));
        changes
    }
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        let mut out: String = text.chars().take(max).collect();
        out.push('…');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::protocol::{parse_line, Event};
    use std::fs;
    use std::path::PathBuf;

    fn fixture_events(name: &str) -> Vec<Event> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name);
        fs::read_to_string(path)
            .expect("fixture")
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(parse_line)
            .collect()
    }

    #[test]
    fn basic_turn_builds_expected_timeline() {
        let mut reducer = Reducer::new();
        let mut timeline = Timeline::default();
        timeline.apply(&reducer.user_message("Read hello.txt"));
        for event in fixture_events("stream-basic.jsonl") {
            timeline.apply(&reducer.apply(event));
        }
        // user message, tool card, assistant text, turn result
        let is_tool = |item: &Item| matches!(item, Item::Tool { tool, .. } if tool.name == "Read" && tool.status == ToolStatus::Done && tool.result.is_some());
        assert!(timeline.items.iter().any(is_tool), "{:#?}", timeline.items);
        let assistant_text: Vec<_> = timeline
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Assistant {
                    text, streaming, ..
                } => Some((text.clone(), *streaming)),
                _ => None,
            })
            .collect();
        assert!(!assistant_text.is_empty());
        assert!(
            assistant_text
                .iter()
                .any(|(t, streaming)| !t.is_empty() && !streaming),
            "{assistant_text:#?}"
        );
        assert!(matches!(
            timeline.items.last(),
            Some(Item::TurnResult { summary, .. }) if !summary.is_error && summary.cost_usd.is_some()
        ));
        assert_eq!(reducer.claude_session_id(), Some("11111111-2222-4333-8444-555555555555"));
        assert!(reducer.model().is_some());
    }

    #[test]
    fn permission_flow_creates_tool_card_and_updates_status() {
        let mut reducer = Reducer::new();
        let mut timeline = Timeline::default();
        let events = fixture_events("stream-tool-permission.jsonl");
        // run until the control_request
        let mut pending_request = None;
        for event in events {
            if let Event::CanUseTool(req) = &event {
                pending_request = Some(req.request_id.clone());
                timeline.apply(&reducer.apply(event));
                break;
            }
            timeline.apply(&reducer.apply(event));
        }
        let request_id = pending_request.expect("can_use_tool");
        let tool = timeline
            .items
            .iter()
            .find_map(|item| match item {
                Item::Tool { tool, .. } => Some(tool),
                _ => None,
            })
            .expect("tool item");
        assert_eq!(tool.name, "Write");
        assert_eq!(tool.status, ToolStatus::AwaitingPermission);
        assert!(tool.input.get("file_path").is_some());

        // allow -> Running
        timeline.apply(&reducer.permission_decision(&request_id, true));
        let tool = timeline
            .items
            .iter()
            .find_map(|item| match item {
                Item::Tool { tool, .. } => Some(tool),
                _ => None,
            })
            .unwrap();
        assert_eq!(tool.status, ToolStatus::Running);

        // tool_result arrives -> Done
        let ev = parse_line(r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_000000000000000000000000","content":"File created successfully at: /example/project/note3.txt"}]}}"#);
        timeline.apply(&reducer.apply(ev));
        let tool = timeline
            .items
            .iter()
            .find_map(|item| match item {
                Item::Tool { tool, .. } => Some(tool),
                _ => None,
            })
            .unwrap();
        assert_eq!(tool.status, ToolStatus::Done);
        assert!(tool.result.as_deref().unwrap().contains("File created"));
    }

    #[test]
    fn denied_permission_marks_tool_denied() {
        let mut reducer = Reducer::new();
        let mut timeline = Timeline::default();
        let mut request_id = None;
        for event in fixture_events("stream-tool-permission.jsonl") {
            if let Event::CanUseTool(req) = &event {
                request_id = Some(req.request_id.clone());
            }
            timeline.apply(&reducer.apply(event));
            if request_id.is_some() {
                break;
            }
        }
        let request_id = request_id.unwrap();
        timeline.apply(&reducer.permission_decision(&request_id, false));
        let tool = timeline
            .items
            .iter()
            .find_map(|item| match item {
                Item::Tool { tool, .. } => Some(tool),
                _ => None,
            })
            .unwrap();
        assert_eq!(tool.status, ToolStatus::Denied);
    }

    #[test]
    fn interrupt_result_ends_streaming_and_notes_stop() {
        let mut reducer = Reducer::new();
        let mut timeline = Timeline::default();
        let start = parse_line(
            r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}"#,
        );
        timeline.apply(&reducer.apply(start));
        let delta = parse_line(
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"hel"}}}"#,
        );
        timeline.apply(&reducer.apply(delta));
        let result = parse_line(r#"{"type":"result","subtype":"error_during_execution","is_error":true,"result":"","session_id":"s1"}"#);
        timeline.apply(&reducer.apply(result));
        let assistant = timeline
            .items
            .iter()
            .find_map(|item| match item {
                Item::Assistant {
                    text, streaming, ..
                } => Some((text.clone(), *streaming)),
                _ => None,
            })
            .unwrap();
        assert_eq!(assistant, ("hel".to_owned(), false));
        match timeline.items.last() {
            Some(Item::TurnResult { summary, .. }) => {
                assert!(summary.is_error);
                assert_eq!(summary.note.as_deref(), Some("已停止"));
            }
            other => panic!("unexpected {:?}", other),
        }
    }

    #[test]
    fn assistant_frame_without_deltas_still_creates_text_item() {
        let mut reducer = Reducer::new();
        let mut timeline = Timeline::default();
        let ev = parse_line(
            r#"{"type":"assistant","message":{"id":"m1","role":"assistant","content":[{"type":"text","text":"hello"}]},"session_id":"s"}"#,
        );
        timeline.apply(&reducer.apply(ev));
        assert!(matches!(
            timeline.items.as_slice(),
            [Item::Assistant { text, streaming: false, .. }] if text == "hello"
        ));
    }

    #[test]
    fn streaming_text_is_replaced_by_final_assistant_block() {
        let mut reducer = Reducer::new();
        let mut timeline = Timeline::default();
        for line in [
            r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"m1","model":"m"}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hel"}}}"#,
            r#"{"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"Hello!"}]}}"#,
        ] {
            timeline.apply(&reducer.apply(parse_line(line)));
        }
        assert_eq!(timeline.items.len(), 1);
        match &timeline.items[0] {
            Item::Assistant {
                text, streaming, ..
            } => {
                assert_eq!(text, "Hello!");
                assert!(!streaming);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn permission_denied_becomes_notice() {
        let ev = parse_line(
            r#"{"type":"system","subtype":"permission_denied","tool_name":"Write","message":"blocked"}"#,
        );
        let mut reducer = Reducer::new();
        let mut timeline = Timeline::default();
        timeline.apply(&reducer.apply(ev));
        assert!(matches!(
            timeline.items.as_slice(),
            [Item::Notice { text, tone: NoticeTone::Warning, .. }] if text.contains("Write")
        ));
    }
}
