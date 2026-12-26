//! ACP provider questions: Qoder form elicitation and CodeBuddy's question
//! extension request.

use serde_json::{Value, json};

use super::*;
use crate::agent::events::{AgentEvent, PermissionOption, QuestionPrompt};

fn request_id_and_raw(value: &Value) -> Option<(String, Value)> {
    let raw_id = value.get("id")?.clone();
    let request_id = match &raw_id {
        Value::String(id) => id.clone(),
        other => other.to_string(),
    };
    Some((request_id, raw_id))
}

fn option_value(raw: &Value) -> Option<String> {
    match raw {
        Value::String(text) => (!text.is_empty()).then(|| text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

/// Options listed in a JSON schema node (`oneOf` / `anyOf` / `enum`, or an
/// array property's `items`).
fn schema_options(node: &Value) -> Vec<PermissionOption> {
    let mut options = Vec::new();
    for key in ["oneOf", "anyOf"] {
        if let Some(list) = node.get(key).and_then(Value::as_array) {
            for item in list {
                let Some(const_value) = item.get("const").and_then(option_value) else {
                    continue;
                };
                let name = item
                    .get("title")
                    .and_then(Value::as_str)
                    .filter(|title| !title.is_empty())
                    .unwrap_or(&const_value)
                    .to_owned();
                let description = item
                    .get("description")
                    .and_then(Value::as_str)
                    .filter(|description| !description.is_empty())
                    .map(str::to_owned)
                    .or_else(|| {
                        item.get("_meta")
                            .and_then(|meta| meta.get("_claude/askUserQuestionOption"))
                            .and_then(|option| option.get("description"))
                            .and_then(Value::as_str)
                            .filter(|description| !description.is_empty())
                            .map(str::to_owned)
                    });
                if !options
                    .iter()
                    .any(|option: &PermissionOption| option.option_id == const_value)
                {
                    options.push(PermissionOption {
                        option_id: const_value,
                        name,
                        kind: "allow_once".to_owned(),
                        description,
                    });
                }
            }
        }
    }
    if let Some(values) = node.get("enum").and_then(Value::as_array) {
        for raw in values {
            let Some(value) = option_value(raw) else {
                continue;
            };
            if !options
                .iter()
                .any(|option: &PermissionOption| option.option_id == value)
            {
                options.push(PermissionOption {
                    option_id: value.clone(),
                    name: value,
                    kind: "allow_once".to_owned(),
                    description: None,
                });
            }
        }
    }
    if options.is_empty()
        && let Some(items) = node.get("items")
    {
        return schema_options(items);
    }
    options
}

fn question_from_schema_property(
    key: &str,
    property: &Value,
    message: &str,
) -> Option<QuestionPrompt> {
    let title = property
        .get("title")
        .and_then(Value::as_str)
        .filter(|title| !title.is_empty());
    let description = property
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("");
    let first_line = description.lines().next().unwrap_or("").trim();
    let question = if !first_line.is_empty() {
        first_line.to_owned()
    } else if let Some(title) = title {
        title.to_owned()
    } else if !message.is_empty() {
        message.to_owned()
    } else {
        return None;
    };
    let header = title.filter(|title| *title != question).map(str::to_owned);
    let multi_select = property.get("type").and_then(Value::as_str) == Some("array")
        || property.get("items").is_some();
    // Only enum-backed fields are choices; free-text companions (`q0_custom`,
    // `q1_other`) and text-only questions have no options and are left out.
    let mut options = schema_options(property);
    if options.is_empty() {
        return None;
    }
    // Qoder also lists option hints in the question description, one
    // `Label: description` per line after the question line.
    let hint_lines: Vec<(&str, &str)> = description
        .lines()
        .skip(1)
        .filter_map(|line| {
            let (label, hint) = line.split_once(':')?;
            let label = label.trim();
            let hint = hint.trim();
            (!label.is_empty() && !hint.is_empty()).then_some((label, hint))
        })
        .collect();
    for option in &mut options {
        if option.description.is_none() {
            option.description = hint_lines
                .iter()
                .find(|(label, _)| *label == option.name)
                .map(|(_, hint)| (*hint).to_owned());
        }
    }
    Some(QuestionPrompt {
        key: key.to_owned(),
        question,
        header,
        options,
        multi_select,
    })
}

fn codebuddy_question_prompts(list: &[Value]) -> Vec<QuestionPrompt> {
    list.iter()
        .enumerate()
        .filter_map(|(index, item)| {
            let key = item
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("q_{index}"));
            let question = item
                .get("question")
                .and_then(Value::as_str)
                .filter(|question| !question.is_empty())?
                .to_owned();
            let header = item
                .get("header")
                .and_then(Value::as_str)
                .filter(|header| !header.is_empty())
                .map(str::to_owned);
            let options = item
                .get("options")
                .and_then(Value::as_array)
                .map(|options| {
                    options
                        .iter()
                        .filter_map(|option| {
                            let label = option
                                .get("label")
                                .and_then(Value::as_str)
                                .filter(|label| !label.is_empty())?;
                            Some(PermissionOption {
                                option_id: label.to_owned(),
                                name: label.to_owned(),
                                kind: "allow_once".to_owned(),
                                description: option
                                    .get("description")
                                    .and_then(Value::as_str)
                                    .filter(|description| !description.is_empty())
                                    .map(str::to_owned),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let multi_select = item
                .get("multiSelect")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Some(QuestionPrompt {
                key,
                question,
                header,
                options,
                multi_select,
            })
        })
        .collect()
}

impl AcpAdapter {
    /// Qoder maps `AskUserQuestion` to an ACP `elicitation/create` form whose
    /// schema properties describe each question.
    pub(super) fn handle_elicitation_create(&mut self, value: &Value) -> Vec<AgentEvent> {
        let Some((request_id, raw_id)) = request_id_and_raw(value) else {
            return Vec::new();
        };
        let Some(params) = value.get("params") else {
            return Vec::new();
        };
        let mode = params.get("mode").and_then(Value::as_str).unwrap_or("form");
        if mode != "form" {
            return Vec::new();
        }
        let Some(properties) = params
            .pointer("/requestedSchema/properties")
            .and_then(Value::as_object)
        else {
            return Vec::new();
        };
        let message = params.get("message").and_then(Value::as_str).unwrap_or("");
        let questions: Vec<QuestionPrompt> = properties
            .iter()
            .filter_map(|(key, property)| question_from_schema_property(key, property, message))
            .collect();
        // A form with no choice-backed fields is answered with a decline so the
        // agent does not wait forever for a free-text answer this UI cannot send.
        let tool_use_id = params
            .get("toolCallId")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let description = questions.first().map(|question| question.question.clone());
        self.block_epoch = self.block_epoch.wrapping_add(1);
        let mut events = self.finish_open_blocks();
        events.push(AgentEvent::QuestionRequest {
            request_id,
            raw_id: Some(raw_id),
            tool_name: "AskUserQuestion".to_owned(),
            input: json!({ "message": message }),
            description,
            tool_use_id,
            questions,
            via_permission: false,
            answer_as_message: false,
        });
        events
    }

    /// CodeBuddy exposes questions through the `_codebuddy.ai/question`
    /// extension request when the client advertises the capability.
    pub(super) fn handle_codebuddy_question(&mut self, value: &Value) -> Vec<AgentEvent> {
        let Some((request_id, raw_id)) = request_id_and_raw(value) else {
            return Vec::new();
        };
        let Some(params) = value.get("params") else {
            return Vec::new();
        };
        let Some(list) = params
            .pointer("/schema/questions")
            .and_then(Value::as_array)
        else {
            return Vec::new();
        };
        let questions = codebuddy_question_prompts(list);
        if questions.is_empty() {
            return Vec::new();
        }
        let tool_use_id = params
            .get("toolCallId")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let description = questions.first().map(|question| question.question.clone());
        self.block_epoch = self.block_epoch.wrapping_add(1);
        let mut events = self.finish_open_blocks();
        events.push(AgentEvent::QuestionRequest {
            request_id,
            raw_id: Some(raw_id),
            tool_name: "AskUserQuestion".to_owned(),
            input: json!({ "questions": Value::Array(list.clone()) }),
            description,
            tool_use_id,
            questions,
            via_permission: false,
            answer_as_message: false,
        });
        events
    }

    /// CodeBuddy's ACP `AskUserQuestion` arrives as a permission request whose
    /// `rawInput.questions` holds the choices; answering it also needs a
    /// `_codebuddy.ai/resolveInterruption` call carrying the selected answers.
    pub(super) fn codebuddy_permission_question(
        &mut self,
        request_id: String,
        raw_id: Value,
        tool_name: String,
        input: Value,
        description: Option<String>,
        tool_use_id: Option<String>,
    ) -> Option<Vec<AgentEvent>> {
        if self.flavor != AcpFlavor::CodeBuddy || tool_name != "AskUserQuestion" {
            return None;
        }
        let list = input.get("questions").and_then(Value::as_array)?;
        let questions = codebuddy_question_prompts(list);
        if questions.is_empty() {
            return None;
        }
        let description = questions
            .first()
            .map(|question| question.question.clone())
            .or(description);
        self.block_epoch = self.block_epoch.wrapping_add(1);
        let mut events = self.finish_open_blocks();
        events.push(AgentEvent::QuestionRequest {
            request_id,
            raw_id: Some(raw_id),
            tool_name,
            input,
            description,
            tool_use_id,
            questions,
            via_permission: true,
            answer_as_message: false,
        });
        Some(events)
    }
}
