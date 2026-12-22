//! Event stream -> timeline (pure data, unit-testable).
//!
//! [`Reducer`] consumes provider-neutral [`AgentEvent`]s and emits [`Change`]s:
//! the reactive UI layer applies them to fine-grained signals (see `state`),
//! while tests use [`Timeline`] to apply changes to a plain `Vec<Item>` and
//! assert on it.

use std::collections::HashMap;

use serde_json::Value;

use super::events::{AgentEvent, MessageAttachment, ToolImage, TurnFinished};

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
    /// The turn ended or the transcript was replayed before a result was recorded.
    Interrupted,
}

impl ToolStatus {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            ToolStatus::Done
                | ToolStatus::Failed
                | ToolStatus::Denied
                | ToolStatus::Interrupted
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolItem {
    pub tool_use_id: String,
    pub name: String,
    pub input: Value,
    pub status: ToolStatus,
    pub result: Option<String>,
    /// Inline images returned with the result (rendered under the result).
    pub images: Vec<ToolImage>,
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
    /// Output tokens produced in this turn (provider usage, or an estimate
    /// from the streamed text when the provider reports none).
    pub output_tokens: Option<u64>,
    /// Generation speed of this turn in output tokens per second.
    pub speed_tps: Option<f64>,
    /// One-line note for the user (interrupted, error, ...).
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    User {
        id: ItemId,
        text: String,
        attachments: Vec<MessageAttachment>,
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
        images: Option<Vec<ToolImage>>,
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
                    images,
                    is_error,
                } => {
                    if let Some(Item::Tool { tool, .. }) =
                        self.items.iter_mut().find(|i| i.id() == *id)
                    {
                        tool.status = *status;
                        if result.is_some() {
                            tool.result = result.clone();
                        }
                        if let Some(images) = images {
                            tool.images = images.clone();
                        }
                        tool.is_error = *is_error;
                    }
                }
            }
        }
    }
}

/// Replay a sequence of agent events through a fresh reducer. A persisted
/// transcript can end mid-call; leftover tools and streams are closed so the
/// restored timeline never keeps spinning.
pub fn replay(events: impl IntoIterator<Item = AgentEvent>) -> (Reducer, Vec<Item>) {
    let mut reducer = Reducer::new();
    let mut timeline = Timeline::default();
    for event in events {
        timeline.apply(&reducer.apply(event));
    }
    timeline.apply(&reducer.interrupt_unfinished(HISTORY_INTERRUPTED));
    (reducer, timeline.items)
}

const HISTORY_INTERRUPTED: &str = "Interrupted before a result was recorded";

/// Reducer: tracks streaming state and translates agent events into timeline changes.
#[derive(Debug, Default)]
pub struct Reducer {
    next_id: ItemId,
    session_id: Option<String>,
    model: Option<String>,
    cwd: Option<String>,
    /// Usage from the most recent `TurnFinished`.
    pub usage: super::events::Usage,
    /// Tool items: `tool_use_id` -> item id.
    tools: HashMap<String, ItemId>,
    /// Pending permission requests: `request_id` -> item id.
    permissions: HashMap<String, ItemId>,
    /// All tool items not yet in a terminal state, for wrapping up on stop.
    open_tools: Vec<ItemId>,
    /// Open streaming blocks: provider block key -> item id.
    blocks: HashMap<String, ItemId>,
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

    /// Record the session id when restoring a history session.
    pub fn set_session_id(&mut self, id: impl Into<String>) {
        self.session_id = Some(id.into());
    }

    pub fn session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }

    pub fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }

    pub fn cwd(&self) -> Option<&str> {
        self.cwd.as_deref()
    }

    /// The user sent a message: show it immediately.
    pub fn user_message(&mut self, text: &str) -> Vec<Change> {
        self.user_message_with_attachments(text, Vec::new())
    }

    /// The user sent a message with attachments: show it immediately.
    /// Anything still open from an earlier turn is closed as interrupted first.
    pub fn user_message_with_attachments(
        &mut self,
        text: &str,
        attachments: Vec<MessageAttachment>,
    ) -> Vec<Change> {
        let mut changes = self.interrupt_unfinished(HISTORY_INTERRUPTED);
        let id = self.alloc();
        changes.push(Change::Append(Item::User {
            id,
            text: text.to_owned(),
            attachments,
        }));
        changes
    }

    /// Close streaming blocks and tools that never received a result. Used at
    /// message boundaries and after replaying a persisted transcript.
    pub fn interrupt_unfinished(&mut self, result: &str) -> Vec<Change> {
        let mut changes = Vec::new();
        for id in self.streaming.drain(..) {
            changes.push(Change::StopStreaming { id });
        }
        let mut ids: Vec<ItemId> = self.open_tools.drain(..).collect();
        for (_, id) in self.permissions.drain() {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        for id in ids {
            changes.push(Change::Tool {
                id,
                status: ToolStatus::Interrupted,
                result: Some(result.to_owned()),
                images: None,
                is_error: false,
            });
        }
        self.blocks.clear();
        changes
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
        if status.is_terminal() {
            self.open_tools.retain(|t| *t != id);
        }
        vec![Change::Tool {
            id,
            status,
            result: None,
            images: None,
            is_error: false,
        }]
    }

    /// The user stopped the current turn: end all streaming items and mark
    /// pending permissions denied.
    pub fn stop(&mut self) -> Vec<Change> {
        let mut changes = Vec::new();
        for id in self.streaming.drain(..) {
            changes.push(Change::StopStreaming { id });
        }
        let mut pending_ids: Vec<ItemId> = Vec::new();
        for (_, id) in self.permissions.drain() {
            pending_ids.push(id);
            changes.push(Change::Tool {
                id,
                status: ToolStatus::Denied,
                result: Some("Stopped".to_owned()),
                images: None,
                is_error: true,
            });
        }
        for id in self.open_tools.clone() {
            if pending_ids.contains(&id) {
                continue;
            }
            changes.push(Change::Tool {
                id,
                status: ToolStatus::Interrupted,
                result: Some("Stopped".to_owned()),
                images: None,
                is_error: false,
            });
        }
        self.open_tools.clear();
        self.blocks.clear();
        changes
    }

    pub fn apply(&mut self, event: AgentEvent) -> Vec<Change> {
        match event {
            AgentEvent::SessionStarted {
                session_id,
                model,
                cwd,
            } => {
                if session_id.is_some() {
                    self.session_id = session_id;
                }
                if model.is_some() {
                    self.model = model;
                }
                if cwd.is_some() {
                    self.cwd = cwd;
                }
                Vec::new()
            }
            AgentEvent::UserMessage { text, attachments } => {
                self.user_message_with_attachments(&text, attachments)
            }
            AgentEvent::TextStart { key } => self.start_block(key, true),
            AgentEvent::ThinkingStart { key } => self.start_block(key, false),
            AgentEvent::TextDelta { key, text } => self.append_block(&key, text),
            AgentEvent::ThinkingDelta { key, text } => self.append_block(&key, text),
            AgentEvent::TextComplete { key, text } => self.complete_block(key, text, true),
            AgentEvent::ThinkingComplete { key, text } => self.complete_block(key, text, false),
            AgentEvent::ToolCall {
                tool_use_id,
                name,
                input,
            } => self.tool_call(tool_use_id, name, input),
            AgentEvent::TurnStarted { .. } => Vec::new(),
            AgentEvent::PermissionRequest {
                request_id,
                raw_id: _,
                tool_name,
                input,
                description: _,
                tool_use_id,
                options: _,
            } => self.permission_request(request_id, tool_name, input, tool_use_id),
            AgentEvent::ToolResult {
                tool_use_id,
                content,
                images,
                is_error,
            } => self.tool_result(tool_use_id, content, images, is_error),
            AgentEvent::Notice { text, tone } => self.notice(text, tone),
            AgentEvent::ModelsListed { .. } => Vec::new(),
            AgentEvent::ReasoningEffortsListed { .. } => Vec::new(),
            AgentEvent::ReasoningEffortChanged { .. } => Vec::new(),
            AgentEvent::PermissionModesListed { .. } => Vec::new(),
            AgentEvent::PermissionModeChanged { .. } => Vec::new(),
            AgentEvent::PermissionModeRequestSucceeded { .. } => Vec::new(),
            AgentEvent::PermissionModeRequestFailed { .. } => Vec::new(),
            AgentEvent::ProviderReady => Vec::new(),
            AgentEvent::TurnFinished(info) => self.turn_finished(info),
            AgentEvent::SlashCommandsListed { .. } => Vec::new(),
        }
    }

    fn start_block(&mut self, key: String, assistant: bool) -> Vec<Change> {
        let id = self.alloc();
        self.blocks.insert(key, id);
        self.streaming.push(id);
        if assistant {
            vec![Change::Append(Item::Assistant {
                id,
                text: String::new(),
                streaming: true,
            })]
        } else {
            vec![Change::Append(Item::Thinking {
                id,
                text: String::new(),
                streaming: true,
            })]
        }
    }

    fn append_block(&mut self, key: &str, text: String) -> Vec<Change> {
        if text.is_empty() {
            return Vec::new();
        }
        let Some(id) = self.blocks.get(key).copied() else {
            return Vec::new();
        };
        vec![Change::AppendText { id, text }]
    }

    fn complete_block(&mut self, key: Option<String>, text: String, assistant: bool) -> Vec<Change> {
        if let Some(key) = key {
            if let Some(id) = self.blocks.remove(&key) {
                self.streaming.retain(|s| *s != id);
                return vec![Change::FinalizeText { id, text }];
            }
        }
        let id = self.alloc();
        if assistant {
            vec![Change::Append(Item::Assistant {
                id,
                text,
                streaming: false,
            })]
        } else {
            vec![Change::Append(Item::Thinking {
                id,
                text,
                streaming: false,
            })]
        }
    }

    fn tool_call(&mut self, tool_use_id: String, name: String, input: Value) -> Vec<Change> {
        if let Some(existing) = self.tools.get(&tool_use_id).copied() {
            return vec![Change::Tool {
                id: existing,
                status: ToolStatus::Running,
                result: None,
                images: None,
                is_error: false,
            }];
        }
        let item_id = self.alloc();
        self.tools.insert(tool_use_id.clone(), item_id);
        self.open_tools.push(item_id);
        vec![Change::Append(Item::Tool {
            id: item_id,
            tool: ToolItem {
                tool_use_id,
                name,
                input,
                status: ToolStatus::Running,
                result: None,
                images: Vec::new(),
                is_error: false,
            },
        })]
    }

    fn permission_request(
        &mut self,
        request_id: String,
        tool_name: String,
        input: Value,
        tool_use_id: Option<String>,
    ) -> Vec<Change> {
        // Prefer the existing tool card found by tool_use_id; otherwise create
        // one keyed by tool_use_id (or the request id).
        let key = tool_use_id.unwrap_or_else(|| request_id.clone());
        let (id, created) = match self.tools.get(&key).copied() {
            Some(id) => (id, None),
            None => {
                let id = self.alloc();
                self.tools.insert(key.clone(), id);
                self.open_tools.push(id);
                let item = Item::Tool {
                    id,
                    tool: ToolItem {
                        tool_use_id: key,
                        name: tool_name,
                        input,
                        status: ToolStatus::AwaitingPermission,
                        result: None,
                        images: Vec::new(),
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
                images: None,
                is_error: false,
            }],
        }
    }

    fn tool_result(
        &mut self,
        tool_use_id: String,
        content: String,
        images: Vec<ToolImage>,
        is_error: bool,
    ) -> Vec<Change> {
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
            images: Some(images),
            is_error,
        }]
    }

    fn notice(&mut self, text: String, tone: NoticeTone) -> Vec<Change> {
        let id = self.alloc();
        vec![Change::Append(Item::Notice { id, text, tone })]
    }

    fn turn_finished(&mut self, result: TurnFinished) -> Vec<Change> {
        let mut changes = Vec::new();
        for id in self.streaming.drain(..) {
            changes.push(Change::StopStreaming { id });
        }
        // Permission requests still pending at the end of a turn are marked denied.
        let mut pending_ids: Vec<ItemId> = Vec::new();
        for (_, id) in self.permissions.drain() {
            pending_ids.push(id);
            changes.push(Change::Tool {
                id,
                status: ToolStatus::Denied,
                result: Some("Turn ended".to_owned()),
                images: None,
                is_error: true,
            });
        }
        // Tools that were running when the turn ended never recorded a result.
        for id in self.open_tools.drain(..) {
            if pending_ids.contains(&id) {
                continue;
            }
            changes.push(Change::Tool {
                id,
                status: ToolStatus::Interrupted,
                result: Some("Turn ended".to_owned()),
                images: None,
                is_error: false,
            });
        }
        self.blocks.clear();
        if result.session_id.is_some() {
            self.session_id = result.session_id.clone();
        }
        self.usage = result.usage;
        let note = if result.subtype == "error_during_execution" {
            Some("Stopped".to_owned())
        } else if result.is_error {
            let detail = result.result_text.trim();
            if detail.is_empty() {
                None
            } else {
                Some(truncate_chars(detail, 300))
            }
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
                output_tokens: (result.usage.output_tokens > 0)
                    .then_some(result.usage.output_tokens),
                speed_tps: None,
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
    use crate::agent::claude::adapter::ClaudeAdapter;
    use crate::agent::claude::protocol::{parse_line, Event};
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

    /// Feed one Claude protocol event through the adapter and the reducer.
    fn feed_claude(
        reducer: &mut Reducer,
        timeline: &mut Timeline,
        adapter: &mut ClaudeAdapter,
        event: Event,
    ) -> Vec<AgentEvent> {
        let agent_events = adapter.parse_event(event);
        for agent_event in &agent_events {
            timeline.apply(&reducer.apply(agent_event.clone()));
        }
        agent_events
    }

    #[test]
    fn basic_turn_builds_expected_timeline() {
        let mut reducer = Reducer::new();
        let mut timeline = Timeline::default();
        let mut adapter = ClaudeAdapter::new();
        timeline.apply(&reducer.user_message("Read hello.txt"));
        for event in fixture_events("stream-basic.jsonl") {
            feed_claude(&mut reducer, &mut timeline, &mut adapter, event);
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
        assert_eq!(
            reducer.session_id(),
            Some("11111111-2222-4333-8444-555555555555")
        );
        assert!(reducer.model().is_some());
    }

    #[test]
    fn permission_flow_creates_tool_card_and_updates_status() {
        let mut reducer = Reducer::new();
        let mut timeline = Timeline::default();
        let mut adapter = ClaudeAdapter::new();
        let events = fixture_events("stream-tool-permission.jsonl");
        // Run until the permission request arrives.
        let mut pending_request = None;
        for event in events {
            if let Event::CanUseTool(req) = &event {
                pending_request = Some(req.request_id.clone());
            }
            feed_claude(&mut reducer, &mut timeline, &mut adapter, event);
            if pending_request.is_some() {
                break;
            }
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

        // Allow -> Running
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
        feed_claude(&mut reducer, &mut timeline, &mut adapter, ev);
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
        let mut adapter = ClaudeAdapter::new();
        let mut request_id = None;
        for event in fixture_events("stream-tool-permission.jsonl") {
            if let Event::CanUseTool(req) = &event {
                request_id = Some(req.request_id.clone());
            }
            feed_claude(&mut reducer, &mut timeline, &mut adapter, event);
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
        let mut adapter = ClaudeAdapter::new();
        let start = parse_line(
            r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}"#,
        );
        feed_claude(&mut reducer, &mut timeline, &mut adapter, start);
        let delta = parse_line(
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"hel"}}}"#,
        );
        feed_claude(&mut reducer, &mut timeline, &mut adapter, delta);
        let result = parse_line(
            r#"{"type":"result","subtype":"error_during_execution","is_error":true,"result":"","session_id":"s1"}"#,
        );
        feed_claude(&mut reducer, &mut timeline, &mut adapter, result);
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
                assert_eq!(summary.note.as_deref(), Some("Stopped"));
            }
            other => panic!("unexpected {:?}", other),
        }
    }

    #[test]
    fn assistant_frame_without_deltas_still_creates_text_item() {
        let mut reducer = Reducer::new();
        let mut timeline = Timeline::default();
        let mut adapter = ClaudeAdapter::new();
        let ev = parse_line(
            r#"{"type":"assistant","message":{"id":"m1","role":"assistant","content":[{"type":"text","text":"hello"}]},"session_id":"s"}"#,
        );
        feed_claude(&mut reducer, &mut timeline, &mut adapter, ev);
        assert!(matches!(
            timeline.items.as_slice(),
            [Item::Assistant { text, streaming: false, .. }] if text == "hello"
        ));
    }

    #[test]
    fn streaming_text_is_replaced_by_final_assistant_block() {
        let mut reducer = Reducer::new();
        let mut timeline = Timeline::default();
        let mut adapter = ClaudeAdapter::new();
        for line in [
            r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"m1","model":"m"}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hel"}}}"#,
            r#"{"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"Hello!"}]}}"#,
        ] {
            feed_claude(&mut reducer, &mut timeline, &mut adapter, parse_line(line));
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
    fn tool_images_and_history_attachments_survive_replay() {
        let attachment = MessageAttachment {
            name: "pasted.png".to_owned(),
            mime: "image/png".to_owned(),
            kind: crate::agent::events::AttachmentKind::Image,
            size: 3,
            thumbnail: None,
            preview: Some("data:image/png;base64,AAAA".to_owned()),
        };
        let (_, items) = replay([
            AgentEvent::UserMessage {
                text: "look at this".to_owned(),
                attachments: vec![attachment],
            },
            AgentEvent::ToolCall {
                tool_use_id: "t1".to_owned(),
                name: "Read".to_owned(),
                input: serde_json::json!({"file_path": "shot.png"}),
            },
            AgentEvent::ToolResult {
                tool_use_id: "t1".to_owned(),
                content: "Read image".to_owned(),
                images: vec![ToolImage::new("image/png", "AAAA")],
                is_error: false,
            },
        ]);
        assert!(matches!(
            &items[0],
            Item::User { attachments, .. } if attachments.len() == 1 && attachments[0].name == "pasted.png"
        ));
        assert!(matches!(
            &items[1],
            Item::Tool { tool, .. }
                if tool.images.len() == 1
                    && tool.images[0].mime == "image/png"
                    && tool.images[0].data_uri() == "data:image/png;base64,AAAA"
        ));
    }

    #[test]
    fn replay_closes_unfinished_streams_and_tools() {
        let (_, items) = replay([
            AgentEvent::UserMessage {
                text: "first".to_owned(),
                attachments: Vec::new(),
            },
            AgentEvent::ThinkingStart {
                key: "k1".to_owned(),
            },
            AgentEvent::ToolCall {
                tool_use_id: "t1".to_owned(),
                name: "Write".to_owned(),
                input: serde_json::json!({"file_path": "a.txt"}),
            },
            AgentEvent::UserMessage {
                text: "second".to_owned(),
                attachments: Vec::new(),
            },
            AgentEvent::ToolCall {
                tool_use_id: "t2".to_owned(),
                name: "Bash".to_owned(),
                input: serde_json::json!({"command": "true"}),
            },
        ]);
        let thinking = items
            .iter()
            .find_map(|item| match item {
                Item::Thinking {
                    streaming, text, ..
                } => Some((*streaming, text.clone())),
                _ => None,
            })
            .expect("thinking item");
        assert_eq!(thinking, (false, String::new()));
        let tools: Vec<_> = items
            .iter()
            .filter_map(|item| match item {
                Item::Tool { tool, .. } => Some((tool.name.as_str(), tool.status)),
                _ => None,
            })
            .collect();
        assert_eq!(
            tools,
            vec![
                ("Write", ToolStatus::Interrupted),
                ("Bash", ToolStatus::Interrupted)
            ]
        );
    }

    #[test]
    fn permission_denied_becomes_notice() {
        let ev = parse_line(
            r#"{"type":"system","subtype":"permission_denied","tool_name":"Write","message":"blocked"}"#,
        );
        let mut reducer = Reducer::new();
        let mut timeline = Timeline::default();
        let mut adapter = ClaudeAdapter::new();
        feed_claude(&mut reducer, &mut timeline, &mut adapter, ev);
        assert!(matches!(
            timeline.items.as_slice(),
            [Item::Notice { text, tone: NoticeTone::Warning, .. }] if text.contains("Write")
        ));
    }
}
