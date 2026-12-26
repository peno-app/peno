//! Reducer unit tests.

use super::*;
use crate::agent::claude::adapter::ClaudeAdapter;
use crate::agent::claude::protocol::{Event, parse_line};
use std::fs;
use std::path::PathBuf;

fn fixture_events(name: &str) -> Vec<Event> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/fixtures")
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
    let ev = parse_line(
        r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_000000000000000000000000","content":"File created successfully at: /example/project/note3.txt"}]}}"#,
    );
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
fn stale_block_completion_after_stop_is_ignored() {
    let mut reducer = Reducer::new();
    let mut timeline = Timeline::default();
    timeline.apply(&reducer.apply(AgentEvent::ThinkingStart {
        key: "k1".to_owned(),
    }));
    timeline.apply(&reducer.apply(AgentEvent::ThinkingDelta {
        key: "k1".to_owned(),
        text: "partial".to_owned(),
    }));
    timeline.apply(&reducer.stop());
    let changes = reducer.apply(AgentEvent::ThinkingComplete {
        key: Some("k1".to_owned()),
        text: "partial".to_owned(),
    });
    assert!(changes.is_empty(), "{changes:#?}");
    timeline.apply(&changes);
    assert_eq!(timeline.items.len(), 1, "{:#?}", timeline.items);
    assert!(matches!(
        &timeline.items[0],
        Item::Thinking {
            text,
            streaming: false,
            ..
        } if text == "partial"
    ));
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
