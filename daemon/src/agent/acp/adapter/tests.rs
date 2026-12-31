//! ACP adapter decoder tests.

use super::super::parse::*;
use super::*;

fn parse_all(adapter: &mut AcpAdapter, lines: &[&str]) -> Vec<AgentEvent> {
    lines
        .iter()
        .flat_map(|line| adapter.parse_line(line))
        .collect()
}

#[test]
fn command_code_set_model_response_settles_switch() {
    let mut adapter = AcpAdapter::new(AcpFlavor::CommandCode, false);
    let events = parse_all(
        &mut adapter,
        &[r#"{"jsonrpc":"2.0","id":"acp-set-model-1","result":{}}"#],
    );
    assert!(
        matches!(
            events.as_slice(),
            [AgentEvent::ModelSwitchSettled { error: None }]
        ),
        "{events:#?}"
    );
}

#[test]
fn command_code_rejected_set_model_reports_error() {
    let mut adapter = AcpAdapter::new(AcpFlavor::CommandCode, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":"acp-set-model-1","error":{"code":-32603,"message":"Unknown model: bad"}}"#,
        ],
    );
    assert!(
        matches!(
            events.as_slice(),
            [AgentEvent::ModelSwitchSettled { error: Some(message) }] if message == "Unknown model: bad"
        ),
        "{events:#?}"
    );
}

#[test]
fn other_acp_flavors_do_not_report_model_switch_settlement() {
    let mut adapter = AcpAdapter::new(AcpFlavor::Qoder, false);
    let events = parse_all(
        &mut adapter,
        &[r#"{"jsonrpc":"2.0","id":"acp-set-model-1","result":{}}"#],
    );
    assert!(events.is_empty(), "{events:#?}");
}

#[test]
fn tool_call_content_extracts_inline_images() {
    let mut adapter = AcpAdapter::new(AcpFlavor::Qoder, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c1","status":"in_progress","title":"Read","kind":"read","rawInput":{"file_path":"shot.png"}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed","content":[{"type":"content","content":{"type":"text","text":"Image"}},{"type":"content","content":{"type":"image","mimeType":"image/png","data":"AAAA"}}]}}}"#,
        ],
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::ToolResult { tool_use_id, content, images, .. }
                if tool_use_id == "c1"
                    && content == "Image"
                    && images.len() == 1
                    && images[0].data == "AAAA"
        )),
        "{events:#?}"
    );
}

#[test]
fn tool_result_extracts_embedded_image_url_payloads() {
    let mut adapter = AcpAdapter::new(AcpFlavor::CodeBuddy, false);
    let embedded = serde_json::to_string(&serde_json::json!([
        {"type":"image_url","image_url":{"url":"data:image/png;base64,AAAA"}}
    ]))
    .unwrap();
    let update = serde_json::json!({
        "jsonrpc":"2.0",
        "method":"session/update",
        "params":{"update":{
            "sessionUpdate":"tool_call_update",
            "toolCallId":"c1",
            "status":"completed",
            "content":[{"type":"content","content":{"type":"text","text":embedded}}]
        }}
    });
    let events = parse_all(&mut adapter, &[&update.to_string()]);
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::ToolResult { tool_use_id, content, images, .. }
                if tool_use_id == "c1"
                    && content.is_empty()
                    && images.len() == 1
                    && images[0].data == "AAAA"
        )),
        "{events:#?}"
    );
}

#[test]
fn thought_and_text_blocks_finalize_at_a_tool_boundary() {
    let mut adapter = AcpAdapter::new(AcpFlavor::CommandCode, false);
    let thought = |message_id: &str, text: &str| {
        format!(
            r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"update":{{"sessionUpdate":"agent_thought_chunk","messageId":"{message_id}","content":{{"type":"text","text":"{text}"}}}}}}}}"#
        )
    };
    let message = |message_id: &str, text: &str| {
        format!(
            r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"update":{{"sessionUpdate":"agent_message_chunk","messageId":"{message_id}","content":{{"type":"text","text":"{text}"}}}}}}}}"#
        )
    };
    let lines = [
        thought("m1", "step "),
        thought("m1", "one"),
        message("m1", "checking"),
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c1","status":"pending","title":"Read: a.txt","kind":"read","rawInput":{"file_path":"a.txt"}}}}"#.to_owned(),
        thought("m2", "step two"),
        message("m2", "done"),
    ];
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let events = parse_all(&mut adapter, &refs);
    let index = |predicate: &dyn Fn(&AgentEvent) -> bool| {
        events
            .iter()
            .position(predicate)
            .unwrap_or_else(|| panic!("missing event: {events:#?}"))
    };
    let thinking_complete = index(&|event| {
        matches!(
            event,
            AgentEvent::ThinkingComplete { key: Some(key), text }
                if key == "acp-thought:m1:0" && text == "step one"
        )
    });
    let text_start =
        index(&|event| matches!(event, AgentEvent::TextStart { key } if key == "acp-text:m1:0"));
    let text_complete = index(&|event| {
        matches!(
            event,
            AgentEvent::TextComplete { key: Some(key), text }
                if key == "acp-text:m1:0" && text == "checking"
        )
    });
    let tool_call =
        index(&|event| matches!(event, AgentEvent::ToolCall { name, .. } if name == "Read"));
    let next_thinking_complete = index(&|event| {
        matches!(
            event,
            AgentEvent::ThinkingComplete { key: Some(key), text }
                if key == "acp-thought:m2:1" && text == "step two"
        )
    });
    assert!(thinking_complete < text_start, "{events:#?}");
    assert!(text_complete < tool_call, "{events:#?}");
    assert!(tool_call < next_thinking_complete, "{events:#?}");
}

#[test]
fn new_thought_message_finalizes_previous_block() {
    let mut adapter = AcpAdapter::new(AcpFlavor::CommandCode, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_thought_chunk","messageId":"m1","content":{"type":"text","text":"first"}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_thought_chunk","messageId":"m2","content":{"type":"text","text":"second"}}}}"#,
        ],
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::ThinkingComplete { key: Some(key), text }
                if key == "acp-thought:m1:0" && text == "first"
        )),
        "{events:#?}"
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::ThinkingStart { key } if key == "acp-thought:m2:0"
        )),
        "{events:#?}"
    );
}

#[test]
fn prompt_end_finalizes_open_thought_before_turn_finished() {
    let mut adapter = AcpAdapter::new(AcpFlavor::CommandCode, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"final thought"}}}}"#,
            r#"{"jsonrpc":"2.0","id":"acp-prompt-1","result":{"stopReason":"end_turn"}}"#,
        ],
    );
    let complete = events
        .iter()
        .position(|event| {
            matches!(
                event,
                AgentEvent::ThinkingComplete { key: Some(key), text }
                    if key == "acp-thought:default:0" && text == "final thought"
            )
        })
        .unwrap_or_else(|| panic!("missing completion: {events:#?}"));
    let finished = events
        .iter()
        .position(|event| matches!(event, AgentEvent::TurnFinished(_)))
        .expect("turn finished");
    assert!(complete < finished, "{events:#?}");
}

#[test]
fn acp_thought_stops_streaming_before_turn_finishes() {
    use crate::agent::reducer::{Item, Reducer, Timeline};

    let mut adapter = AcpAdapter::new(AcpFlavor::CommandCode, false);
    let mut reducer = Reducer::new();
    let mut timeline = Timeline::default();
    for line in [
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_thought_chunk","messageId":"m1","content":{"type":"text","text":"thinking"}}}}"#,
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","messageId":"m1","content":{"type":"text","text":"reply"}}}}"#,
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c1","status":"pending","title":"Read: a.txt","kind":"read","rawInput":{"file_path":"a.txt"}}}}"#,
    ] {
        for event in adapter.parse_line(line) {
            timeline.apply(&reducer.apply(event));
        }
    }
    let thinking: Vec<_> = timeline
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Thinking {
                streaming, text, ..
            } => Some((*streaming, text.clone())),
            _ => None,
        })
        .collect();
    let assistant: Vec<_> = timeline
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Assistant {
                streaming, text, ..
            } => Some((*streaming, text.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        thinking,
        vec![(false, "thinking".to_owned())],
        "{:#?}",
        timeline.items
    );
    assert_eq!(
        assistant,
        vec![(false, "reply".to_owned())],
        "{:#?}",
        timeline.items
    );
}

#[test]
fn decodes_session_new_models_and_streams_text_and_tool() {
    let mut adapter = AcpAdapter::new(AcpFlavor::Qoder, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"config_option_update","configOptions":[{"type":"select","id":"model","category":"model","currentValue":"fast","options":[{"value":"auto","name":"Auto"},{"value":"fast","name":"Fast"}]}]}}}"#,
            r#"{"jsonrpc":"2.0","id":"acp-session-new","result":{"sessionId":"sid-1","models":{"availableModels":[{"modelId":"auto","name":"Auto"},{"modelId":"fast","name":"Fast"}]},"configOptions":[{"id":"model","category":"model","currentValue":"fast","options":[{"value":"fast","name":"Fast"}]}]}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","messageId":"m1","content":{"type":"text","text":"Hel"}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","messageId":"m1","content":{"type":"text","text":"lo"}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c1","status":"pending","title":"echo hi","kind":"execute","rawInput":{"command":"echo hi"},"_meta":{"qoder":{"toolName":"Bash"}}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed","content":[{"type":"content","content":{"type":"text","text":"hi"}}]}}}"#,
            r#"{"jsonrpc":"2.0","id":"acp-prompt-1","result":{"stopReason":"end_turn","usage":{"inputTokens":5,"outputTokens":3}}}"#,
        ],
    );
    assert!(events.iter().any(|event| matches!(event, AgentEvent::SessionStarted { session_id: Some(id), .. } if id == "sid-1")), "{events:#?}");
    assert!(
        events
            .iter()
            .any(|event| matches!(event, AgentEvent::ModelsListed { models } if models.len() == 2))
    );
    assert!(events.iter().any(|event| matches!(
        event,
        AgentEvent::ModelsListed { models }
            if models.iter().any(|model| model.id == "fast" && model.is_default)
    )));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, AgentEvent::TextDelta { text, .. } if text == "Hel"))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, AgentEvent::ToolCall { name, .. } if name == "Bash"))
    );
    assert!(
        events.iter().any(
            |event| matches!(event, AgentEvent::ToolResult { content, .. } if content == "hi")
        )
    );
    assert!(events.iter().any(|event| matches!(event, AgentEvent::TurnFinished(finished) if !finished.is_error && finished.usage.input_tokens == 5)));
}

#[test]
fn thought_level_config_option_becomes_effort_state() {
    let mut adapter = AcpAdapter::new(AcpFlavor::Qoder, false);
    let events = adapter.parse_line(
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"config_option_update","configOptions":[{"type":"select","id":"reasoning_effort","name":"Reasoning Effort","category":"thought_level","currentValue":"high","options":[{"value":"low","name":"Low"},{"value":"medium","name":"Medium"},{"value":"high","name":"High"}]}]}}}"#,
    );
    assert!(events.iter().any(|event| matches!(
        event,
        AgentEvent::ReasoningEffortsListed { config_id, options, selected, allow_default }
            if config_id.as_deref() == Some("reasoning_effort")
                && options.len() == 3
                && selected.as_deref() == Some("high")
                && !allow_default
    )));
}

#[test]
fn codebuddy_model_effort_options_parse_from_metadata() {
    let mut adapter = AcpAdapter::new(AcpFlavor::CodeBuddy, false)
        .with_permission_modes(crate::agent::codebuddy::permission_mode_from_agent);
    // initialize first so the adapter is ready for session updates.
    adapter.parse_line(
        r#"{"jsonrpc":"2.0","id":"init","result":{"protocolVersion":1,"agentCapabilities":{}}}"#,
    );
    let events = adapter.parse_line(
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"config_option_update","configOptions":[{"type":"select","id":"model","category":"model","currentValue":"cb-two","options":[{"value":"cb-one","name":"CB One","_meta":{"supportsReasoning":true,"effortOptions":[{"value":"high","name":"High"}]}},{"value":"cb-two","name":"CB Two","_meta":{"supportsReasoning":true,"effortOptions":[{"value":"low","name":"Low"},{"value":"medium","name":"Medium"},{"value":"high","name":"High"}]}}]}]}}}"#,
    );
    let models = events
        .iter()
        .find_map(|event| match event {
            AgentEvent::ModelsListed { models } => Some(models.clone()),
            _ => None,
        })
        .expect("models listed from config options");
    let one = models.iter().find(|model| model.id == "cb-one").unwrap();
    let two = models.iter().find(|model| model.id == "cb-two").unwrap();
    assert_eq!(
        one.reasoning_efforts
            .iter()
            .map(|option| option.id.as_str())
            .collect::<Vec<_>>(),
        ["high", "enabled"]
    );
    assert_eq!(
        two.reasoning_efforts
            .iter()
            .map(|option| option.id.as_str())
            .collect::<Vec<_>>(),
        ["low", "medium", "high", "enabled"]
    );
}

#[test]
fn codebuddy_paid_channel_models_get_distinct_display_names() {
    let mut adapter = AcpAdapter::new(AcpFlavor::CodeBuddy, false);
    adapter.parse_line(
        r#"{"jsonrpc":"2.0","id":"acp-init","result":{"protocolVersion":1,"agentCapabilities":{}}}"#,
    );
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":"acp-session-new","result":{"sessionId":"sid-1","models":{"currentModelId":"hy4.1-flash","availableModels":[{"modelId":"hy4.1-flash","name":"Hy4.1 flash","_meta":{"credits":"x0.00 credits"}},{"modelId":"hy4.1-flash-paid","name":"Hy4.1 flash","_meta":{"credits":"x0.03 credits"}}]}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"config_option_update","configOptions":[{"type":"select","id":"model","category":"model","currentValue":"hy4.1-flash","options":[{"value":"hy4.1-flash","name":"Hy4.1 flash","_meta":{"credits":"x0.00 credits"}},{"value":"hy4.1-flash-paid","name":"Hy4.1 flash","_meta":{"credits":"x0.03 credits"}}]}]}}}"#,
        ],
    );
    let listed: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            AgentEvent::ModelsListed { models } => Some(models),
            _ => None,
        })
        .collect();
    assert_eq!(listed.len(), 2, "{events:#?}");
    for models in listed {
        let name = |id: &str| {
            models
                .iter()
                .find(|model| model.id == id)
                .map(|model| model.name.as_str())
        };
        assert_eq!(name("hy4.1-flash"), Some("Hy4.1 flash"));
        assert_eq!(name("hy4.1-flash-paid"), Some("Hy4.1 flash (Paid)"));
    }
}

#[test]
fn effort_config_id_follows_the_advertised_option() {
    let mut adapter = AcpAdapter::new(AcpFlavor::Qoder, false);
    let events = adapter.parse_line(
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"config_option_update","configOptions":[{"type":"select","id":"effortLevel","name":"Effort","category":"thought_level","currentValue":"high","options":[{"value":"low","name":"Low"},{"value":"high","name":"High"}]}]}}}"#,
    );
    assert!(events.iter().any(|event| matches!(
        event,
        AgentEvent::ReasoningEffortsListed { config_id, options, selected, .. }
            if config_id.as_deref() == Some("effortLevel")
                && options.len() == 2
                && selected.as_deref() == Some("high")
    )));
}

#[test]
fn missing_thought_level_option_clears_effort_choices() {
    let mut adapter = AcpAdapter::new(AcpFlavor::Qoder, false);
    let events = adapter.parse_line(
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"config_option_update","configOptions":[{"type":"select","id":"mode","name":"Mode","category":"mode","currentValue":"default","options":[{"value":"default","name":"Default"}]}]}}}"#,
    );
    assert!(events.iter().any(|event| matches!(
        event,
        AgentEvent::ReasoningEffortsListed { config_id, options, selected, allow_default }
            if config_id.is_none()
                && options.is_empty()
                && selected.is_none()
                && !allow_default
    )));
}

#[test]
fn maps_qoder_permission_modes_from_session_and_current_mode_updates() {
    let mut adapter = AcpAdapter::new(AcpFlavor::Qoder, false)
        .with_permission_modes(crate::agent::qoder::permission_mode_from_agent);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":"acp-session-new","result":{"sessionId":"sid-1","modes":{"availableModes":[{"id":"default","name":"Default"},{"id":"acceptEdits","name":"Accept Edits"},{"id":"auto","name":"Auto"},{"id":"dontAsk","name":"Don't Ask"},{"id":"yolo","name":"Bypass Permissions"}],"currentModeId":"default"},"configOptions":[{"type":"select","id":"mode","name":"Mode","category":"mode","currentValue":"default","options":[{"value":"default","name":"Default"},{"value":"acceptEdits","name":"Accept Edits"},{"value":"auto","name":"Auto"},{"value":"dontAsk","name":"Don't Ask"},{"value":"yolo","name":"Bypass Permissions"}]}]}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"current_mode_update","currentModeId":"yolo"}}}"#,
        ],
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::PermissionModesListed { config_id, modes, current }
                if config_id.as_deref() == Some("mode")
                    && modes == &vec![
                        PermissionMode::Ask,
                        PermissionMode::AcceptEdits,
                        PermissionMode::Auto,
                        PermissionMode::FullAccess,
                    ]
                    && *current == Some(PermissionMode::Ask)
        )),
        "{events:#?}"
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::PermissionModeChanged {
                mode: Some(PermissionMode::FullAccess)
            }
        )),
        "{events:#?}"
    );
}

#[test]
fn maps_codebuddy_permission_modes_and_mode_request_outcomes() {
    let mut adapter = AcpAdapter::new(AcpFlavor::CodeBuddy, false)
        .with_permission_modes(crate::agent::codebuddy::permission_mode_from_agent);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"config_option_update","configOptions":[{"type":"select","id":"mode","name":"Permission Mode","category":"mode","currentValue":"auto","options":[{"value":"default","name":"Always Ask"},{"value":"acceptEdits","name":"Accept Edits"},{"value":"auto","name":"Auto"},{"value":"dontAsk","name":"Don't Ask"},{"value":"bypassPermissions","name":"Bypass Permissions"},{"value":"fullAccess","name":"Full Access"}]}]}}}"#,
            r#"{"jsonrpc":"2.0","id":"acp-set-permission-mode-1","result":{"configOptions":[{"type":"select","id":"mode","category":"mode","currentValue":"fullAccess","options":[{"value":"fullAccess","name":"Full Access"}]}]}}"#,
            r#"{"jsonrpc":"2.0","id":"acp-set-permission-mode-2","error":{"code":-32000,"message":"Session is busy while a turn is running"}}"#,
        ],
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::PermissionModesListed { config_id, modes, current }
                if config_id.as_deref() == Some("mode")
                    && modes == &vec![
                        PermissionMode::Ask,
                        PermissionMode::AcceptEdits,
                        PermissionMode::Auto,
                        PermissionMode::FullAccess,
                    ]
                    && *current == Some(PermissionMode::Auto)
        )),
        "{events:#?}"
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::PermissionModeRequestSucceeded { request_id }
                if request_id == "acp-set-permission-mode-1"
        )),
        "{events:#?}"
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::PermissionModeRequestFailed { request_id, busy: true, .. }
                if request_id == "acp-set-permission-mode-2"
        )),
        "{events:#?}"
    );
}

#[test]
fn decodes_permission_request_options_and_legacy_kinds() {
    let mut adapter = AcpAdapter::new(AcpFlavor::Qoder, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":7,"method":"session/request_permission","params":{"sessionId":"sid","options":[{"optionId":"proceed_once","name":"Allow","kind":"allow_once"},{"optionId":"cancel","name":"Reject","kind":"reject_once"}],"toolCall":{"toolCallId":"c1","title":"Write note.txt","kind":"edit","rawInput":{"file_path":"/tmp/note.txt","content":"x"},"_meta":{"qoder":{"toolName":"Write"}}}}}"#,
        ],
    );
    let Some(AgentEvent::PermissionRequest {
        raw_id,
        tool_name,
        options,
        tool_use_id,
        ..
    }) = events.first()
    else {
        panic!("expected permission request: {events:#?}");
    };
    assert_eq!(raw_id.as_ref(), Some(&serde_json::json!(7)));
    assert_eq!(tool_name, "Write");
    assert_eq!(tool_use_id.as_deref(), Some("c1"));
    assert_eq!(options.len(), 2);
    assert_eq!(options[0].option_id, "proceed_once");
}

#[test]
fn ignores_qoder_cleanup_lines_and_replay_until_load_response() {
    let mut adapter = AcpAdapter::new(AcpFlavor::Qoder, true);
    let events = parse_all(
        &mut adapter,
        &[
            "Received interrupt signal. Cleaning up resources...",
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"old"}}}}"#,
            r#"{"jsonrpc":"2.0","id":"acp-session-load","result":{"sessionId":"sid","models":{"availableModels":[{"modelId":"auto","name":"Auto"}]}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"new"}}}}"#,
        ],
    );
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, AgentEvent::TextDelta { text, .. } if text == "old"))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, AgentEvent::TextDelta { text, .. } if text == "new"))
    );
}

#[test]
fn initialize_response_requests_session_open() {
    let mut adapter = AcpAdapter::new(AcpFlavor::CodeBuddy, false);
    let events = parse_all(
        &mut adapter,
        &[r#"{"jsonrpc":"2.0","id":"acp-init","result":{"protocolVersion":1}}"#],
    );
    assert!(
        matches!(events.as_slice(), [AgentEvent::ProviderReady]),
        "{events:#?}"
    );
}

#[test]
fn auth_waits_for_authenticate_response_before_session_open() {
    let mut adapter = AcpAdapter::new(AcpFlavor::Antigravity, false).with_auth("gemini-api-key");
    let init =
        adapter.parse_line(r#"{"jsonrpc":"2.0","id":"acp-init","result":{"protocolVersion":1}}"#);
    assert!(init.is_empty(), "{init:#?}");
    let ready = adapter.parse_line(r#"{"jsonrpc":"2.0","id":"acp-authenticate","result":{}}"#);
    assert!(
        matches!(ready.as_slice(), [AgentEvent::ProviderReady]),
        "{ready:#?}"
    );
}

#[test]
fn decodes_codebuddy_tool_names_and_raw_output() {
    let mut adapter = AcpAdapter::new(AcpFlavor::CodeBuddy, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c1","status":"in_progress","title":"Bash","kind":"other","input":{},"rawInput":{},"_meta":{"codebuddy.ai/toolName":"Bash"}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c1","status":"pending","title":"`echo hi`","kind":"execute","rawInput":{"command":"echo hi","description":"Echo hi"},"_meta":{"codebuddy.ai/toolName":"Bash"}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed","rawOutput":{"type":"text","text":"Stdout: hi\r\n\nExit Code: 0"}}}}"#,
        ],
    );
    let calls: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            AgentEvent::ToolCall { name, input, .. } => Some((name.clone(), input.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(calls.len(), 1, "{events:#?}");
    assert_eq!(calls[0].0, "Bash");
    assert_eq!(
        calls[0].1,
        serde_json::json!({"command":"echo hi","description":"Echo hi"})
    );
    assert!(events.iter().any(|event| matches!(event, AgentEvent::ToolResult { content, .. } if content.contains("Stdout: hi"))), "{events:#?}");
}

#[test]
fn splits_assistant_text_around_tool_calls() {
    use crate::agent::reducer::{Item, replay};
    let mut adapter = AcpAdapter::new(AcpFlavor::Qoder, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","messageId":"m1","content":{"type":"text","text":"before"}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c1","status":"pending","title":"Bash","kind":"execute","rawInput":{"command":"ls"},"_meta":{"qoder":{"toolName":"Bash"}}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed","content":[{"type":"content","content":{"type":"text","text":"ok"}}]}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","messageId":"m1","content":{"type":"text","text":"after"}}}}"#,
        ],
    );
    let starts: Vec<&String> = events
        .iter()
        .filter_map(|event| match event {
            AgentEvent::TextStart { key } => Some(key),
            _ => None,
        })
        .collect();
    assert_eq!(starts.len(), 2, "{events:#?}");
    assert_ne!(starts[0], starts[1], "text blocks must not share a key");
    let (_, items) = replay(events);
    assert!(
        matches!(&items[0], Item::Assistant { text, .. } if text == "before"),
        "{items:#?}"
    );
    assert!(matches!(&items[1], Item::Tool { .. }), "{items:#?}");
    assert!(
        matches!(&items[2], Item::Assistant { text, .. } if text == "after"),
        "{items:#?}"
    );
}

#[test]
fn restores_mcp_wrapped_tool_names() {
    let (name, input) = tool_name_and_input(&serde_json::json!({
        "rawInput": { "toolName": "mcp__docs__search", "arguments": { "q": "acp" } },
        "_meta": { "qoder": { "toolName": "mcp_call" } }
    }));
    assert_eq!(name, "search");
    assert_eq!(input, serde_json::json!({ "q": "acp" }));
}

#[test]
fn extracts_credit_multipliers_from_model_descriptions_and_metadata() {
    assert_eq!(
        parse_credit_multiplier("Vision · 0.30x Credit").as_deref(),
        Some("0.30x")
    );
    assert_eq!(
        parse_credit_multiplier("x0.29 credits").as_deref(),
        Some("0.29x")
    );
    assert_eq!(parse_credit_multiplier("fake model"), None);
    assert_eq!(parse_credit_multiplier("x credits"), None);

    let mut adapter = AcpAdapter::new(AcpFlavor::Qoder, false);
    let events = adapter.parse_line(
        r#"{"jsonrpc":"2.0","id":"acp-session-new","result":{"sessionId":"sid-1","models":{"availableModels":[{"modelId":"auto","name":"Auto","description":"Vision · 0.30x Credit"},{"modelId":"smodel","name":"Sonus","description":"Reasoning · Vision · 8.00x Credit"}]}}}"#,
    );
    let models: Vec<_> = events
        .iter()
        .find_map(|event| match event {
            AgentEvent::ModelsListed { models } => Some(models.clone()),
            _ => None,
        })
        .expect("models listed");
    assert_eq!(models[0].credit_multiplier.as_deref(), Some("0.30x"));
    assert_eq!(models[1].credit_multiplier.as_deref(), Some("8.00x"));

    let mut adapter = AcpAdapter::new(AcpFlavor::CodeBuddy, false);
    let events = adapter.parse_line(
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"config_option_update","configOptions":[{"type":"select","id":"model","category":"model","currentValue":"hy4std","options":[{"value":"hy4std","name":"Hy4","description":"x0.29 credits","_meta":{"credits":"x0.29 credits"}},{"value":"hy4flash-free","name":"Hy4 flash","description":"x0.00 credits","_meta":{"credits":"x0.00 credits"}}]}]}}}"#,
    );
    let models: Vec<_> = events
        .iter()
        .find_map(|event| match event {
            AgentEvent::ModelsListed { models } => Some(models.clone()),
            _ => None,
        })
        .expect("models listed");
    assert_eq!(models[0].credit_multiplier.as_deref(), Some("0.29x"));
    assert_eq!(models[1].credit_multiplier.as_deref(), Some("0.00x"));
}

#[test]
fn antigravity_decodes_models_thinking_level_and_command_tools() {
    let mut adapter = AcpAdapter::new(AcpFlavor::Antigravity, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":"acp-session-new","result":{"sessionId":"sid-agy","configOptions":[{"type":"select","id":"model","name":"Model","category":"model","currentValue":"fake-agy-one","options":[{"value":"fake-agy-one","name":"Fake Agy One"},{"value":"fake-agy-two","name":"Fake Agy Two"}]},{"type":"select","id":"thinking_level","name":"Thinking Level","category":"thought_level","currentValue":"medium","options":[{"value":"low","name":"Low"},{"value":"medium","name":"Medium"},{"value":"high","name":"High"}]}]}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c1","status":"pending","title":"echo hi","kind":"execute","rawInput":{"CommandLine":"echo hi","Cwd":"/tmp"}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed","rawOutput":{"combinedOutput":"hi\n","exitCode":0}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c2","status":"pending","title":"ls","kind":"execute","rawInput":{"command":"ls"}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"c2","status":"failed","rawOutput":{"combinedOutput":"boom","exitCode":2}}}}"#,
        ],
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, AgentEvent::ModelsListed { models } if models.len() == 2)),
        "{events:#?}"
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::ReasoningEffortsListed { config_id, options, selected, .. }
                if config_id.as_deref() == Some("thinking_level")
                    && options.len() == 3
                    && selected.as_deref() == Some("medium")
        )),
        "{events:#?}"
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::SessionStarted { session_id: Some(id), model: Some(model), .. }
                if id == "sid-agy" && model == "fake-agy-one"
        )),
        "{events:#?}"
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::ToolCall { tool_use_id, name, input }
                if tool_use_id == "c1"
                    && name == "execute"
                    && input == &serde_json::json!({"command":"echo hi","cwd":"/tmp"})
        )),
        "{events:#?}"
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::ToolResult { tool_use_id, content, is_error, .. }
                if tool_use_id == "c1" && content == "hi\n" && !is_error
        )),
        "{events:#?}"
    );
    assert!(events.iter().any(|event| matches!(
        event,
        AgentEvent::ToolResult { tool_use_id, content, is_error, .. }
            if tool_use_id == "c2" && content.contains("boom") && content.contains("Exit Code: 2") && *is_error
    )), "{events:#?}");
}

#[test]
fn antigravity_auth_error_adds_login_hint() {
    let mut adapter = AcpAdapter::new(AcpFlavor::Antigravity, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":"acp-session-new","error":{"code":-32000,"message":"Authentication required"}}"#,
        ],
    );
    assert!(events.iter().any(|event| matches!(
        event,
        AgentEvent::Notice { text, .. } if text.contains("Antigravity") && text.contains("agy login")
    )), "{events:#?}");
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::TurnFinished(finished) if finished.is_error
        )),
        "{events:#?}"
    );
}

#[test]
fn resumed_session_load_without_session_id_still_starts_session() {
    let mut adapter = AcpAdapter::for_resume(AcpFlavor::Qoder, Some("sid-resumed"));
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"sid-resumed","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"old"}}}}"#,
            r#"{"jsonrpc":"2.0","id":"acp-session-load","result":{"modes":{},"models":{"availableModels":[],"currentModelId":"efficient"},"configOptions":[{"type":"select","id":"model","category":"model","currentValue":"efficient","options":[{"value":"efficient","name":"Efficient"}]}]}}"#,
        ],
    );
    assert!(
        events
            .iter()
            .all(|event| !matches!(event, AgentEvent::TextDelta { .. })),
        "replayed text must stay ignored: {events:#?}"
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::SessionStarted { session_id: Some(id), .. } if id == "sid-resumed"
        )),
        "session must become ready with the resumed id: {events:#?}"
    );
}

#[test]
fn maps_command_code_modes_from_modes_state_only() {
    let mut adapter = AcpAdapter::new(AcpFlavor::CommandCode, false)
        .with_permission_modes(crate::agent::commandcode::permission_mode_from_agent);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":"acp-session-new","result":{"sessionId":"sid-cc","modes":{"availableModes":[{"id":"default","name":"Standard"},{"id":"auto-accept","name":"Accept Edits"},{"id":"plan","name":"Plan"},{"id":"dont-ask","name":"Don't Ask"},{"id":"bypass","name":"Bypass Permissions"}],"currentModeId":"default"},"configOptions":[{"type":"select","id":"model","category":"model","currentValue":"m1","options":[{"value":"m1","name":"M1"}]}],"models":{"currentModelId":"m1","availableModels":[{"modelId":"m1","name":"M1"}]}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"current_mode_update","currentModeId":"auto-accept"}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"current_mode_update","currentModeId":"bypass"}}}"#,
        ],
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::PermissionModesListed { config_id, modes, current }
                if config_id.is_none()
                    && modes == &vec![
                        PermissionMode::Ask,
                        PermissionMode::AcceptEdits,
                        PermissionMode::FullAccess,
                    ]
                    && *current == Some(PermissionMode::Ask)
        )),
        "{events:#?}"
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::PermissionModeChanged {
                mode: Some(PermissionMode::AcceptEdits)
            }
        )),
        "{events:#?}"
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::PermissionModeChanged {
                mode: Some(PermissionMode::FullAccess)
            }
        )),
        "{events:#?}"
    );
}

#[test]
fn command_code_tool_titles_map_back_to_tool_names() {
    let mut adapter = AcpAdapter::new(AcpFlavor::CommandCode, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c1","status":"pending","title":"Edit: /x/a.txt","kind":"edit","rawInput":{"file_path":"/x/a.txt","old_string":"a","new_string":"b"}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c2","status":"pending","title":"Write: /x/b.txt","kind":"edit","rawInput":{"file_path":"/x/b.txt","content":"hi"}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c3","status":"pending","title":"Shell: ls -la","kind":"execute","rawInput":{"command":"ls -la"}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c4","status":"pending","title":"mcp__docs__search","kind":"other","rawInput":{"q":"acp"}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c5","status":"pending","title":"ask_user_question","kind":"think","rawInput":{"questions":[{"question":"Which framework?","options":[{"label":"React"}]}]}}}}"#,
        ],
    );
    let names: Vec<(String, String)> = events
        .iter()
        .filter_map(|event| match event {
            AgentEvent::ToolCall {
                tool_use_id, name, ..
            } => Some((tool_use_id.clone(), name.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        names,
        vec![
            ("c1".to_owned(), "Edit".to_owned()),
            ("c2".to_owned(), "Write".to_owned()),
            ("c3".to_owned(), "Bash".to_owned()),
            ("c4".to_owned(), "mcp__docs__search".to_owned()),
            ("c5".to_owned(), "AskUserQuestion".to_owned()),
        ],
        "{events:#?}"
    );
}

#[test]
fn command_code_question_permission_requests_are_named() {
    let mut adapter = AcpAdapter::new(AcpFlavor::CommandCode, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":"perm-1","method":"session/request_permission","params":{"sessionId":"sid","options":[{"optionId":"option_0","name":"React: UI library","kind":"allow_once"},{"optionId":"option_1","name":"Vue: UI library","kind":"allow_once"}],"toolCall":{"toolCallId":"q1","title":"Pick one","kind":"other","status":"pending","rawInput":{"question":"Which framework?","options":["React","Vue"]}}}}"#,
        ],
    );
    let Some(AgentEvent::PermissionRequest {
        tool_name,
        options,
        input,
        ..
    }) = events.first()
    else {
        panic!("expected permission request: {events:#?}");
    };
    assert_eq!(tool_name, "AskUserQuestion");
    assert_eq!(options.len(), 2);
    assert_eq!(input["question"], "Which framework?");
}

#[test]
fn command_code_usage_update_sets_turn_context_window() {
    let mut adapter = AcpAdapter::new(AcpFlavor::CommandCode, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"usage_update","used":1234,"size":200000,"cost":{"amount":0.01,"currency":"USD"}}}}"#,
            r#"{"jsonrpc":"2.0","id":"acp-prompt-1","result":{"stopReason":"end_turn","usage":{"inputTokens":10,"outputTokens":2}}}"#,
        ],
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::TurnFinished(finished)
                if finished.context_window == Some(200000)
                    && finished.context_tokens == Some(1234)
                    && finished.total_cost_usd == Some(0.01)
                    && finished.usage.input_tokens == 10
        )),
        "{events:#?}"
    );
}

#[test]
fn command_code_usage_keeps_cached_tokens_out_of_input() {
    let mut adapter = AcpAdapter::new(AcpFlavor::CommandCode, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":"acp-prompt-1","result":{"stopReason":"end_turn","usage":{"inputTokens":100,"outputTokens":2,"cachedReadTokens":60,"cachedWriteTokens":5}}}"#,
        ],
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::TurnFinished(finished)
                if finished.usage.input_tokens == 35
                    && finished.usage.cache_read_input_tokens == 60
                    && finished.usage.cache_creation_input_tokens == 5
                    && finished.usage.output_tokens == 2
        )),
        "{events:#?}"
    );
}

#[test]
fn command_code_auth_error_adds_login_hint() {
    let mut adapter = AcpAdapter::new(AcpFlavor::CommandCode, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":"acp-session-new","error":{"code":-32000,"message":"Not authenticated. Run `cmd login` in a terminal first."}}"#,
        ],
    );
    assert!(events.iter().any(|event| matches!(
        event,
        AgentEvent::Notice { text, .. } if text.contains("Command Code") && text.contains("command-code login")
    )), "{events:#?}");
}

#[test]
fn opencode_tool_call_waits_for_update_input_and_fills_permission_request() {
    let mut adapter = AcpAdapter::new(AcpFlavor::OpenCode, false);
    let lines = [
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c1","status":"pending","title":"write","kind":"edit","rawInput":{}}}}"#,
    ];
    let events = parse_all(&mut adapter, &lines);
    assert!(
        events.is_empty(),
        "empty pending call must wait: {events:#?}"
    );

    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"in_progress","rawInput":{"filePath":"/example/project/note.txt","content":"banana"}}}}"#,
        ],
    );
    let Some(AgentEvent::ToolCall {
        tool_use_id,
        name,
        input,
    }) = events.first()
    else {
        panic!("expected merged tool call: {events:#?}");
    };
    assert_eq!(tool_use_id, "c1");
    assert_eq!(name, "Write");
    assert_eq!(input["file_path"], "/example/project/note.txt");
    assert_eq!(input["content"], "banana");

    // opencode#7370: the permission request repeats the call with rawInput {}.
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":"perm-1","method":"session/request_permission","params":{"sessionId":"sid","options":[{"optionId":"once","name":"Allow once","kind":"allow_once"},{"optionId":"always","name":"Always allow","kind":"allow_always"},{"optionId":"reject","name":"Reject","kind":"reject_once"}],"toolCall":{"toolCallId":"c1","title":"write","kind":"edit","status":"pending","rawInput":{}}}}"#,
        ],
    );
    let Some(AgentEvent::PermissionRequest {
        tool_name,
        input,
        options,
        ..
    }) = events.first()
    else {
        panic!("expected permission request: {events:#?}");
    };
    assert_eq!(tool_name, "Write");
    assert_eq!(input["file_path"], "/example/project/note.txt");
    assert_eq!(
        crate::agent::acp::protocol::select_option(options, true, true).as_deref(),
        Some("always")
    );

    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed","content":[{"type":"content","content":{"type":"text","text":"File created successfully at: /example/project/note.txt"}}]}}}"#,
        ],
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::ToolResult { tool_use_id, content, is_error: false, .. }
                if tool_use_id == "c1" && content.contains("File created")
        )),
        "{events:#?}"
    );
}

#[test]
fn opencode_partial_initial_tool_input_waits_for_update_arguments() {
    let mut adapter = AcpAdapter::new(AcpFlavor::OpenCode, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c2","status":"pending","title":"shell","kind":"execute","rawInput":{"cwd":"/tmp/project"}}}}"#,
        ],
    );
    assert!(
        events.is_empty(),
        "partial cwd-only input must not emit a tool card yet: {events:#?}"
    );
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"c2","status":"in_progress","rawInput":{"command":"echo real-tool-ok","cwd":"/tmp/project"}}}}"#,
        ],
    );
    let Some(AgentEvent::ToolCall { name, input, .. }) = events.first() else {
        panic!("expected merged shell tool call: {events:#?}");
    };
    assert_eq!(name, "Bash");
    assert_eq!(input["command"], "echo real-tool-ok");
    assert_eq!(input["cwd"], "/tmp/project");
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"c2","status":"completed","rawInput":null,"content":[{"type":"content","content":{"type":"text","text":"real-tool-ok\n"}}]}}}"#,
        ],
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::ToolResult { tool_use_id, content, is_error: false, .. }
                if tool_use_id == "c2" && content.contains("real-tool-ok")
        )),
        "{events:#?}"
    );
}

#[test]
fn opencode_child_session_updates_stay_out_of_parent_timeline() {
    let mut adapter = AcpAdapter::new(AcpFlavor::OpenCode, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"child noise"},"_meta":{"opencode/child-session":{"sessionId":"ses_child"}}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"child-call","status":"pending","title":"bash","rawInput":{},"_meta":{"opencode/child-session":{"sessionId":"ses_child"}}}}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"parent reply"}}}}"#,
        ],
    );
    assert!(events.iter().all(
        |event| !matches!(event, AgentEvent::TextDelta { text, .. } if text.contains("child"))
    ));
    assert!(
        events
            .iter()
            .all(|event| !matches!(event, AgentEvent::ToolCall { .. }))
    );
    assert!(
        events.iter().any(
            |event| matches!(event, AgentEvent::TextDelta { text, .. } if text == "parent reply")
        ),
        "{events:#?}"
    );
}

#[test]
fn opencode_usage_update_sets_context_tokens_window_and_cost() {
    let mut adapter = AcpAdapter::new(AcpFlavor::OpenCode, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"usage_update","used":1234,"size":200000,"cost":{"amount":0.012,"currency":"USD"}}}}"#,
            r#"{"jsonrpc":"2.0","id":"acp-prompt-1","result":{"stopReason":"end_turn","usage":{"inputTokens":1200,"outputTokens":340,"totalTokens":1540}}}"#,
        ],
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::TurnFinished(finished)
                if finished.context_window == Some(200000)
                    && finished.context_tokens == Some(1234)
                    && finished.total_cost_usd == Some(0.012)
                    && finished.usage.input_tokens == 1200
                    && finished.usage.output_tokens == 340
        )),
        "{events:#?}"
    );
    // The snapshot belongs to one turn; a later prompt without usage_update
    // must not reuse it.
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":"acp-prompt-2","result":{"stopReason":"end_turn","usage":{"inputTokens":10,"outputTokens":2}}}"#,
        ],
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::TurnFinished(finished)
                if finished.context_tokens.is_none() && finished.total_cost_usd.is_none()
        )),
        "{events:#?}"
    );
}

#[test]
fn opencode_config_options_parse_models_and_effort_without_permission_modes() {
    let mut adapter = AcpAdapter::new(AcpFlavor::OpenCode, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":"acp-session-new","result":{"sessionId":"sid-oc","modes":{"availableModes":[{"id":"build","name":"Build"},{"id":"plan","name":"Plan"}],"currentModeId":"build"},"configOptions":[{"type":"select","id":"model","category":"model","currentValue":"fake/model-two","options":[{"value":"fake/model-one","name":"Fake Model One"},{"value":"fake/model-two","name":"Fake Model Two"}]},{"type":"select","id":"effort","category":"thought_level","currentValue":"default","options":[{"value":"default","name":"Default"},{"value":"high","name":"High"}]},{"type":"select","id":"mode","category":"mode","currentValue":"build","options":[{"value":"build","name":"Build"},{"value":"plan","name":"Plan"}]}]}}"#,
        ],
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::ModelsListed { models }
                if models.len() == 2
                    && models.iter().any(|model| model.id == "fake/model-two" && model.is_default)
        )),
        "{events:#?}"
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::ReasoningEffortsListed { config_id, options, selected, .. }
                if config_id.as_deref() == Some("effort")
                    && options.iter().any(|option| option.id == "high")
                    && selected.as_deref() == Some("default")
        )),
        "{events:#?}"
    );
    assert!(
        events
            .iter()
            .all(|event| !matches!(event, AgentEvent::PermissionModesListed { .. })),
        "build/plan are agents, not permission modes: {events:#?}"
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::SessionStarted { session_id: Some(id), model: Some(model), .. }
                if id == "sid-oc" && model == "fake/model-two"
        )),
        "{events:#?}"
    );
}

#[test]
fn opencode_auth_error_adds_login_hint() {
    let mut adapter = AcpAdapter::new(AcpFlavor::OpenCode, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":"acp-session-new","error":{"code":-32000,"message":"Authentication required"}}"#,
        ],
    );
    assert!(events.iter().any(|event| matches!(
        event,
        AgentEvent::Notice { text, .. } if text.contains("OpenCode") && text.contains("opencode auth login")
    )), "{events:#?}");
}

#[test]
fn fx_config_options_parse_models_effort_modes_and_tool_names() {
    let mut adapter = AcpAdapter::new(AcpFlavor::Fx, false)
        .with_permission_modes(crate::agent::fx::permission_mode_from_agent);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":"acp-session-new","result":{"sessionId":"sid-fx","modes":{"availableModes":[{"id":"auto","name":"Auto"},{"id":"ask","name":"Ask"},{"id":"full-access","name":"Full Access"}],"currentModeId":"ask"},"configOptions":[{"type":"select","id":"provider","category":"model_config","currentValue":"fake","options":[{"value":"fake","name":"Fake"}]},{"type":"select","id":"model","category":"model","currentValue":"fake/fx-two","options":[{"value":"fake/fx-one","name":"Fake fx One"},{"value":"fake/fx-two","name":"Fake fx Two"}]},{"type":"select","id":"mode","category":"mode","currentValue":"ask","options":[{"value":"auto","name":"Auto"},{"value":"ask","name":"Ask"},{"value":"full-access","name":"Full Access"}]},{"type":"select","id":"effort","category":"thought_level","currentValue":"medium","options":[{"value":"low","name":"Low"},{"value":"medium","name":"Medium"},{"value":"high","name":"High"}]}]}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"call-1","name":"write_file","title":"Running","kind":"edit","status":"pending","rawInput":{"path":"/example/project/note.txt","content":"banana"}}}}"#,
            r#"{"jsonrpc":"2.0","id":"perm-1","method":"session/request_permission","params":{"sessionId":"sid-fx","options":[{"optionId":"allow_once","name":"Allow once","kind":"allow_once"},{"optionId":"allow_always","name":"Allow for this session","kind":"allow_always"},{"optionId":"reject_once","name":"Reject","kind":"reject_once"}],"toolCall":{"toolCallId":"call-1","name":"write_file","title":"Running","kind":"edit","rawInput":{"path":"/example/project/note.txt","content":"banana"}}}}"#,
        ],
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::ModelsListed { models }
                if models.len() == 2
                    && models.iter().any(|model| model.id == "fake/fx-two" && model.is_default)
        )),
        "{events:#?}"
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::ReasoningEffortsListed { config_id, options, selected, .. }
                if config_id.as_deref() == Some("effort")
                    && options.iter().any(|option| option.id == "high")
                    && selected.as_deref() == Some("medium")
        )),
        "{events:#?}"
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::PermissionModesListed { config_id, modes, current }
                if config_id.as_deref() == Some("mode")
                    && modes.len() == 3
                    && modes.contains(&crate::agent::events::PermissionMode::Ask)
                    && modes.contains(&crate::agent::events::PermissionMode::Auto)
                    && modes.contains(&crate::agent::events::PermissionMode::FullAccess)
                    && *current == Some(crate::agent::events::PermissionMode::Ask)
        )),
        "{events:#?}"
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::ToolCall { tool_use_id, name, input }
                if tool_use_id == "call-1"
                    && name == "Write"
                    && input["file_path"] == "/example/project/note.txt"
        )),
        "{events:#?}"
    );
    let options = events
        .iter()
        .find_map(|event| match event {
            AgentEvent::PermissionRequest {
                tool_name, options, ..
            } if tool_name == "Write" => Some(options.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        crate::agent::acp::protocol::select_option(&options, true, false).as_deref(),
        Some("allow_once")
    );
    assert_eq!(
        crate::agent::acp::protocol::select_option(&options, true, true).as_deref(),
        Some("allow_always")
    );
    assert_eq!(
        crate::agent::acp::protocol::select_option(&options, false, false).as_deref(),
        Some("reject_once")
    );
}

#[test]
fn fx_config_write_response_updates_catalog_and_usage_tracks_turn_cost() {
    let mut adapter = AcpAdapter::new(AcpFlavor::Fx, false)
        .with_permission_modes(crate::agent::fx::permission_mode_from_agent);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":"acp-set-config-1","result":{"configOptions":[{"type":"select","id":"model","category":"model","currentValue":"fake/fx-one","options":[{"value":"fake/fx-one","name":"Fake fx One"},{"value":"fake/fx-two","name":"Fake fx Two"}]},{"type":"select","id":"mode","category":"mode","currentValue":"auto","options":[{"value":"auto","name":"Auto"},{"value":"ask","name":"Ask"},{"value":"full-access","name":"Full Access"}]}]}}"#,
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"usage_update","used":1234,"size":200000,"cost":{"amount":0.02,"currency":"USD"}}}}"#,
            r#"{"jsonrpc":"2.0","id":"acp-prompt-1","result":{"stopReason":"end_turn","usage":{"inputTokens":1200,"outputTokens":340,"totalTokens":1540}}}"#,
        ],
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::ModelsListed { models }
                if models.iter().any(|model| model.id == "fake/fx-one" && model.is_default)
        )),
        "{events:#?}"
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::PermissionModesListed { current, .. }
                if *current == Some(crate::agent::events::PermissionMode::Auto)
        )),
        "{events:#?}"
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::TurnFinished(finished)
                if finished.context_window == Some(200000)
                    && finished.context_tokens == Some(1234)
                    && finished.total_cost_usd == Some(0.02)
                    && finished.usage.input_tokens == 1200
                    && finished.usage.output_tokens == 340
        )),
        "{events:#?}"
    );
}

#[test]
fn fx_auth_error_adds_login_hint() {
    let mut adapter = AcpAdapter::new(AcpFlavor::Fx, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":"acp-session-new","error":{"code":-32000,"message":"Authentication required. Run fx login to sign in."}}"#,
        ],
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            AgentEvent::Notice { text, .. } if text.contains("fx:") && text.contains("fx login")
        )),
        "{events:#?}"
    );
}

#[test]
fn qoder_elicitation_form_becomes_question_request() {
    let mut adapter = AcpAdapter::new(AcpFlavor::Qoder, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":"elic-1","method":"elicitation/create","params":{"mode":"form","sessionId":"sid","toolCallId":"q1","message":"Answer","requestedSchema":{"type":"object","properties":{"q0":{"type":"string","title":"Framework","description":"Which framework?\nReact: UI library\nVue: UI library","oneOf":[{"const":"React","title":"React"},{"const":"Vue","title":"Vue"}]},"q1":{"type":"array","title":"Languages","description":"Which languages?\nTypeScript: typed\nRust: systems","items":{"anyOf":[{"const":"TypeScript","title":"TypeScript"},{"const":"Rust","title":"Rust"}]}}},"required":["q0","q1"]},"_meta":{}}}"#,
        ],
    );
    let Some(AgentEvent::QuestionRequest {
        request_id,
        raw_id,
        tool_name,
        tool_use_id,
        questions,
        ..
    }) = events.first()
    else {
        panic!("expected question request: {events:#?}");
    };
    assert_eq!(request_id, "elic-1");
    assert_eq!(raw_id.as_ref(), Some(&serde_json::json!("elic-1")));
    assert_eq!(tool_name, "AskUserQuestion");
    assert_eq!(tool_use_id.as_deref(), Some("q1"));
    assert_eq!(questions.len(), 2);
    assert_eq!(questions[0].key, "q0");
    assert_eq!(questions[0].question, "Which framework?");
    assert_eq!(questions[0].header.as_deref(), Some("Framework"));
    assert_eq!(
        questions[0]
            .options
            .iter()
            .map(|option| option.option_id.as_str())
            .collect::<Vec<_>>(),
        ["React", "Vue"]
    );
    assert_eq!(
        questions[0].options[0].description.as_deref(),
        Some("UI library")
    );
    assert!(!questions[0].multi_select);
    assert_eq!(questions[1].key, "q1");
    assert_eq!(questions[1].question, "Which languages?");
    assert!(questions[1].multi_select);
    assert_eq!(
        questions[1]
            .options
            .iter()
            .map(|option| option.option_id.as_str())
            .collect::<Vec<_>>(),
        ["TypeScript", "Rust"]
    );
}

#[test]
fn antigravity_elicitation_form_uses_option_consts_and_skips_other() {
    let mut adapter = AcpAdapter::new(AcpFlavor::Antigravity, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":"elic-agy","method":"elicitation/create","params":{"mode":"form","sessionId":"sid","toolCallId":"q1","message":"The agent has 2 questions.","requestedSchema":{"type":"object","properties":{"q1":{"type":"string","title":"Which framework?","oneOf":[{"const":"1","title":"(Recommended) React"},{"const":"2","title":"Vue"}]},"q1_other":{"type":"string","title":"Other","description":"Optional free-form answer to: Which framework?"}},"required":["q1"]}}}"#,
        ],
    );
    let Some(AgentEvent::QuestionRequest {
        request_id,
        tool_name,
        questions,
        ..
    }) = events.first()
    else {
        panic!("expected question request: {events:#?}");
    };
    assert_eq!(request_id, "elic-agy");
    assert_eq!(tool_name, "AskUserQuestion");
    assert_eq!(questions.len(), 1);
    assert_eq!(questions[0].key, "q1");
    assert_eq!(questions[0].question, "Which framework?");
    assert!(questions[0].header.is_none());
    assert!(!questions[0].multi_select);
    assert_eq!(
        questions[0]
            .options
            .iter()
            .map(|option| (option.option_id.as_str(), option.name.as_str()))
            .collect::<Vec<_>>(),
        [("1", "(Recommended) React"), ("2", "Vue")]
    );
}

#[test]
fn opencode_elicitation_form_parses_multi_select_and_skips_custom() {
    let mut adapter = AcpAdapter::new(AcpFlavor::OpenCode, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":"elic-oc","method":"elicitation/create","params":{"mode":"form","sessionId":"sid","toolCallId":"q1","message":"Questions","requestedSchema":{"type":"object","properties":{"q0":{"type":"string","title":"Framework","description":"Which framework?","oneOf":[{"const":"react","title":"React","description":"UI library"},{"const":"vue","title":"Vue"}]},"q0_custom":{"type":"string","title":"Framework (other)","description":"Type your own answer"},"q1":{"type":"array","title":"Languages","description":"Which languages?","items":{"anyOf":[{"const":"ts","title":"TypeScript"},{"const":"rs","title":"Rust"}]}},"q1_custom":{"type":"string","title":"Languages (other)","description":"Add your own answer"}},"required":["q0","q1"]}}}"#,
        ],
    );
    let Some(AgentEvent::QuestionRequest { questions, .. }) = events.first() else {
        panic!("expected question request: {events:#?}");
    };
    assert_eq!(questions.len(), 2);
    assert_eq!(questions[0].key, "q0");
    assert_eq!(questions[0].question, "Which framework?");
    assert_eq!(questions[0].header.as_deref(), Some("Framework"));
    assert!(!questions[0].multi_select);
    assert_eq!(
        questions[0]
            .options
            .iter()
            .map(|option| (option.option_id.as_str(), option.name.as_str()))
            .collect::<Vec<_>>(),
        [("react", "React"), ("vue", "Vue")]
    );
    assert_eq!(
        questions[0].options[0].description.as_deref(),
        Some("UI library")
    );
    assert_eq!(questions[1].key, "q1");
    assert_eq!(questions[1].question, "Which languages?");
    assert_eq!(questions[1].header.as_deref(), Some("Languages"));
    assert!(questions[1].multi_select);
    assert_eq!(
        questions[1]
            .options
            .iter()
            .map(|option| option.option_id.as_str())
            .collect::<Vec<_>>(),
        ["ts", "rs"]
    );
}

#[test]
fn choice_less_elicitation_form_is_declined_instead_of_dropped() {
    let mut adapter = AcpAdapter::new(AcpFlavor::OpenCode, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":"elic-free","method":"elicitation/create","params":{"mode":"form","sessionId":"sid","message":"Questions","requestedSchema":{"type":"object","properties":{"q0":{"type":"string","title":"Notes","description":"Anything else?"}}}}}"#,
        ],
    );
    let Some(AgentEvent::QuestionRequest {
        request_id,
        questions,
        ..
    }) = events.first()
    else {
        panic!("expected question request: {events:#?}");
    };
    assert_eq!(request_id, "elic-free");
    assert!(questions.is_empty());
}

#[test]
fn codebuddy_question_request_becomes_question_prompt() {
    let mut adapter = AcpAdapter::new(AcpFlavor::CodeBuddy, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":"cbq-1","method":"_codebuddy.ai/question","params":{"sessionId":"sid","toolCallId":"q1","inputType":"question","schema":{"questions":[{"id":"q_0","question":"Which framework?","header":"Framework","options":[{"label":"React","description":"UI library"},{"label":"Vue","description":"UI library"}],"multiSelect":false},{"id":"q_1","question":"Which languages?","options":[{"label":"TypeScript"},{"label":"Rust"}],"multiSelect":true}]}}}"#,
        ],
    );
    let Some(AgentEvent::QuestionRequest {
        request_id,
        raw_id,
        tool_name,
        tool_use_id,
        questions,
        ..
    }) = events.first()
    else {
        panic!("expected question request: {events:#?}");
    };
    assert_eq!(request_id, "cbq-1");
    assert_eq!(raw_id.as_ref(), Some(&serde_json::json!("cbq-1")));
    assert_eq!(tool_name, "AskUserQuestion");
    assert_eq!(tool_use_id.as_deref(), Some("q1"));
    assert_eq!(questions.len(), 2);
    assert_eq!(questions[0].key, "q_0");
    assert_eq!(questions[0].question, "Which framework?");
    assert_eq!(questions[0].header.as_deref(), Some("Framework"));
    assert_eq!(questions[0].options[0].name, "React");
    assert_eq!(
        questions[0].options[0].description.as_deref(),
        Some("UI library")
    );
    assert!(!questions[0].multi_select);
    assert_eq!(questions[1].key, "q_1");
    assert!(questions[1].multi_select);
    assert_eq!(
        questions[1]
            .options
            .iter()
            .map(|option| option.option_id.as_str())
            .collect::<Vec<_>>(),
        ["TypeScript", "Rust"]
    );
}

#[test]
fn codebuddy_permission_request_with_questions_becomes_question_prompt() {
    let mut adapter = AcpAdapter::new(AcpFlavor::CodeBuddy, false);
    let events = parse_all(
        &mut adapter,
        &[
            r#"{"jsonrpc":"2.0","id":0,"method":"session/request_permission","params":{"sessionId":"sid","options":[{"optionId":"allow_always","name":"Always Allow","kind":"allow_always"},{"optionId":"allow","name":"Allow","kind":"allow_once"},{"optionId":"reject","name":"Reject","kind":"reject_once"}],"toolCall":{"toolCallId":"call-1","title":"AskUserQuestion","kind":"other","status":"pending","rawInput":{"questions":[{"question":"Which framework?","header":"Framework","options":[{"label":"React","description":"UI library"},{"label":"Vue","description":"UI library"}]}]},"_meta":{"codebuddy.ai/toolName":"AskUserQuestion"}}}}"#,
        ],
    );
    let Some(AgentEvent::QuestionRequest {
        request_id,
        raw_id,
        tool_name,
        tool_use_id,
        questions,
        via_permission,
        ..
    }) = events.first()
    else {
        panic!("expected question request: {events:#?}");
    };
    assert_eq!(request_id, "0");
    assert_eq!(raw_id.as_ref(), Some(&serde_json::json!(0)));
    assert_eq!(tool_name, "AskUserQuestion");
    assert_eq!(tool_use_id.as_deref(), Some("call-1"));
    assert!(*via_permission);
    assert_eq!(questions.len(), 1);
    assert_eq!(questions[0].key, "q_0");
    assert_eq!(questions[0].question, "Which framework?");
    assert_eq!(questions[0].options[0].name, "React");
}
