use super::*;

pub(super) fn tokens_total(value: &Value) -> Option<u64> {
    let n = |key: &str| value.get(key).and_then(Value::as_u64).unwrap_or(0);
    let mut sum = n("input")
        .saturating_add(n("output"))
        .saturating_add(n("reasoning"))
        .saturating_add(n("inputTokens"))
        .saturating_add(n("outputTokens"))
        .saturating_add(n("cachedReadTokens"))
        .saturating_add(n("cachedWriteTokens"));
    if let Some(cache) = value.get("cache") {
        sum = sum
            .saturating_add(cache.get("read").and_then(Value::as_u64).unwrap_or(0))
            .saturating_add(cache.get("write").and_then(Value::as_u64).unwrap_or(0));
    }
    (sum > 0).then_some(sum)
}

pub(super) fn is_synthetic(part: &Value) -> bool {
    part.get("synthetic").and_then(Value::as_bool) == Some(true)
}

pub(super) fn user_text_from_parts(parts: &[Value]) -> String {
    parts
        .iter()
        .filter(|part| {
            part.get("type").and_then(Value::as_str) == Some("text") && !is_synthetic(part)
        })
        .filter_map(|part| part.get("text").and_then(Value::as_str))
        .filter(|text| !text.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn state_output_text(state: &Value) -> String {
    match state.get("output") {
        Some(Value::String(text)) => return text.clone(),
        Some(Value::Null) | None => {}
        Some(other) => return other.to_string(),
    }
    let blocks = state
        .get("content")
        .or_else(|| state.get("output"))
        .and_then(Value::as_array);
    if let Some(blocks) = blocks {
        let text: Vec<&str> = blocks
            .iter()
            .filter_map(|block| {
                let kind = block.get("type").and_then(Value::as_str);
                if kind.is_none() || kind == Some("text") {
                    block.get("text").and_then(Value::as_str)
                } else {
                    None
                }
            })
            .collect();
        if !text.is_empty() {
            return text.join("\n");
        }
    }
    String::new()
}

pub(super) fn error_output(error: Option<&Value>, fallback: String) -> String {
    match error {
        Some(Value::String(text)) if !text.trim().is_empty() => text.clone(),
        Some(Value::Null) | None => fallback,
        Some(other) => other.to_string(),
    }
}

pub(super) fn append_parts(
    parts: &[Value],
    at_ms: Option<u64>,
    events: &mut Vec<TimedEvent>,
    usage_tokens: &mut Option<u64>,
    call_counter: &mut usize,
) {
    for part in parts {
        let Some(kind) = part.get("type").and_then(Value::as_str) else {
            continue;
        };
        match kind {
            "text" => {
                if is_synthetic(part) {
                    continue;
                }
                let text = part.get("text").and_then(Value::as_str).unwrap_or("");
                if !text.trim().is_empty() {
                    events.push((
                        AgentEvent::TextComplete {
                            key: None,
                            text: text.to_owned(),
                        },
                        at_ms,
                    ));
                }
            }
            "reasoning" => {
                let text = part.get("text").and_then(Value::as_str).unwrap_or("");
                if !text.trim().is_empty() {
                    events.push((
                        AgentEvent::ThinkingComplete {
                            key: None,
                            text: text.to_owned(),
                        },
                        at_ms,
                    ));
                }
            }
            "tool" => {
                let raw_name = part
                    .get("tool")
                    .or_else(|| part.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("tool");
                let name = tools::canonical_tool_name(raw_name)
                    .unwrap_or(raw_name)
                    .to_owned();
                let call_id = part
                    .get("callID")
                    .or_else(|| part.get("call_id"))
                    .or_else(|| part.get("id"))
                    .and_then(Value::as_str)
                    .filter(|id| !id.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| {
                        *call_counter += 1;
                        format!("opencode-call-{}", *call_counter)
                    });
                let state = part.get("state").filter(|state| state.is_object());
                let input = state
                    .and_then(|state| state.get("input"))
                    .cloned()
                    .filter(|input| !input.is_null())
                    .unwrap_or_else(|| json!({}));
                let input = tools::normalize_tool_input(&name, input);
                events.push((
                    AgentEvent::ToolCall {
                        tool_use_id: call_id.clone(),
                        name,
                        input,
                    },
                    at_ms,
                ));
                let status = state
                    .and_then(|state| state.get("status"))
                    .and_then(Value::as_str);
                if let Some(state) = state {
                    match status {
                        Some("completed") => {
                            events.push((
                                AgentEvent::ToolResult {
                                    tool_use_id: call_id,
                                    content: state_output_text(state),
                                    images: Vec::new(),
                                    is_error: false,
                                },
                                at_ms,
                            ));
                        }
                        Some("error" | "failed") => {
                            let output = state_output_text(state);
                            events.push((
                                AgentEvent::ToolResult {
                                    tool_use_id: call_id,
                                    content: error_output(state.get("error"), output),
                                    images: Vec::new(),
                                    is_error: true,
                                },
                                at_ms,
                            ));
                        }
                        _ => {}
                    }
                } else if let Some(error) = part.get("error").filter(|value| !value.is_null()) {
                    events.push((
                        AgentEvent::ToolResult {
                            tool_use_id: call_id,
                            content: error_output(Some(error), String::new()),
                            images: Vec::new(),
                            is_error: true,
                        },
                        at_ms,
                    ));
                } else if let Some(output) = part
                    .get("output")
                    .filter(|value| !value.is_null() && value.as_str() != Some(""))
                {
                    events.push((
                        AgentEvent::ToolResult {
                            tool_use_id: call_id,
                            content: state_output_text(&json!({ "output": output })),
                            images: Vec::new(),
                            is_error: false,
                        },
                        at_ms,
                    ));
                }
            }
            "step-finish" | "step_finish" => {
                if let Some(tokens) = part
                    .get("tokens")
                    .or_else(|| part.get("usage"))
                    .and_then(tokens_total)
                {
                    *usage_tokens = Some(tokens);
                }
            }
            _ => {}
        }
    }
}

