//! Phone conversation and history projection within the relay frame budget.

use super::view::{controls, label, summary};
use super::CAPABILITIES;

use crate::agent::reducer::{NoticeTone as DesktopTone, ToolStatus as DesktopToolStatus};
use crate::state::{ItemData, SessionModel, Store, tool_action_summary};
use relay_probe::app::{Interaction, Message, NoticeTone, ToolStatus, View, MAX_FRAME_BYTES};

// Structured message frames reserve metadata for each entry and a larger
// conversation header (session, interaction, controls, queued prompts, envelope).
pub(super) const MESSAGE_OVERHEAD: usize = 192;
const CONVERSATION_HEADER: usize = 4096;
const TEXT_BUDGET: usize = MAX_FRAME_BYTES - CONVERSATION_HEADER;

// Walk from the streaming end, charging JSON escapes without allocating an
// encoded copy. The remaining frame budget bounds one item's text.
fn message_tail<'a>(text: &'a str, remaining: &mut usize) -> &'a str {
    let mut budget = *remaining;
    let mut start = text.len();
    for ch in text.chars().rev() {
        let cost = match ch {
            '"' | '\\' | '\n' | '\r' | '\t' | '\u{08}' | '\u{0c}' => 2,
            '\0'..='\u{1f}' => 6,
            _ => ch.len_utf8(),
        };
        if cost > budget {
            break;
        }
        budget -= cost;
        *remaining -= cost;
        start -= ch.len_utf8();
    }
    &text[start..]
}

impl From<DesktopToolStatus> for ToolStatus {
    fn from(status: DesktopToolStatus) -> Self {
        match status {
            DesktopToolStatus::Running => Self::Running,
            DesktopToolStatus::AwaitingPermission => Self::AwaitingPermission,
            DesktopToolStatus::Denied => Self::Denied,
            DesktopToolStatus::Done => Self::Done,
            DesktopToolStatus::Failed => Self::Failed,
            DesktopToolStatus::Interrupted => Self::Interrupted,
        }
    }
}

fn notice_tone(tone: DesktopTone) -> NoticeTone {
    match tone {
        DesktopTone::Info => NoticeTone::Info,
        DesktopTone::Warning => NoticeTone::Warning,
        DesktopTone::Error => NoticeTone::Error,
    }
}

pub(super) enum Built {
    Message(Message),
    Skip,
    Full,
}

pub(super) fn build_message(
    index: usize,
    data: &ItemData,
    remaining: &mut usize,
    truncated: &mut bool,
) -> Built {
    let included = match data {
        ItemData::User { text, attachments } => !text.trim().is_empty() || !attachments.is_empty(),
        ItemData::Assistant { text, streaming } => !text.trim().is_empty() || *streaming,
        ItemData::Thinking {
            text, streaming, ..
        } => !text.trim().is_empty() || *streaming,
        ItemData::Tool(_) => true,
        ItemData::Notice { text, .. } => !text.trim().is_empty(),
        ItemData::TurnResult(turn) => turn
            .note
            .as_deref()
            .is_some_and(|note| !note.trim().is_empty()),
    };
    if !included {
        return Built::Skip;
    }
    if *remaining < MESSAGE_OVERHEAD {
        return Built::Full;
    }
    *remaining -= MESSAGE_OVERHEAD;
    let id = index as u64 + 1;
    let message = match data {
        ItemData::User { text, attachments } => {
            let mut body = text.clone();
            let mut thumbnails = Vec::new();
            for file in attachments {
                if let Some(jpeg) = &file.thumbnail {
                    if !body.is_empty() { body.push('\n'); }
                    body.push_str("[Image]");
                    thumbnails.push(jpeg.clone());
                    continue;
                }
                if !body.is_empty() {
                    body.push('\n');
                }
                body.push_str(&format!(
                    "{} · {}",
                    file.name,
                    crate::state::composer::format_size(file.size)
                ));
            }
            let text = clipped(&body, remaining, truncated);
            if !thumbnails.is_empty() {
                let cost = thumbnails.iter().map(|s| s.len() + 3).sum::<usize>() + 16;
                if cost <= *remaining && text == body {
                    *remaining -= cost;
                } else {
                    thumbnails.clear();
                }
            }
            Message::User { id, text, thumbnails }
        }
        ItemData::Assistant { text, streaming } => Message::Assistant {
            id,
            text: clipped(text, remaining, truncated),
            streaming: *streaming,
        },
        ItemData::Thinking {
            text,
            streaming,
            duration_ms,
            ..
        } => Message::Thinking {
            id,
            text: clipped(text, remaining, truncated),
            streaming: *streaming,
            duration_ms: *duration_ms,
        },
        ItemData::Tool(tool) => Message::Tool {
            id,
            name: label(&tool.name, truncated),
            summary: tool_action_summary(&tool.name, &tool.input),
            status: tool.status.into(),
            output: tool
                .result
                .as_deref()
                .filter(|output| !output.trim().is_empty())
                .map(|output| clipped(output, remaining, truncated)),
        },
        ItemData::Notice { text, tone } => Message::Notice {
            id,
            text: clipped(text, remaining, truncated),
            tone: notice_tone(*tone),
        },
        ItemData::TurnResult(turn) => {
            let text = turn.note.as_deref().unwrap_or_default();
            Message::Notice {
                id,
                text: clipped(text, remaining, truncated),
                tone: if turn.is_error {
                    NoticeTone::Error
                } else {
                    NoticeTone::Info
                },
            }
        }
    };
    Built::Message(message)
}

fn clipped(text: &str, remaining: &mut usize, truncated: &mut bool) -> String {
    let tail = message_tail(text, remaining);
    *truncated |= tail.len() < text.len();
    tail.to_owned()
}

fn page(
    model: SessionModel,
    indices: impl Iterator<Item = usize>,
    remaining: &mut usize,
    truncated: &mut bool,
) -> (Vec<Message>, bool) {
    let mut messages = Vec::new();
    let mut has_more = false;
    model.items.with_untracked(|items| {
        for index in indices {
            let Some(slot) = items.get(index) else {
                continue;
            };
            match slot
                .data
                .with_untracked(|data| build_message(index, data, remaining, truncated))
            {
                Built::Message(message) => messages.push(message),
                Built::Skip => {}
                Built::Full => {
                    has_more = true;
                    break;
                }
            }
        }
    });
    messages.reverse();
    (messages, has_more)
}

pub(super) fn conversation(store: Store, model: SessionModel) -> View {
    let mut truncated = false;
    let session = summary(store, model, &mut truncated);
    let count = model.items.with_untracked(Vec::len);
    let mut remaining = TEXT_BUDGET;
    let (messages, has_more) = page(model, (0..count).rev(), &mut remaining, &mut truncated);
    let interaction = model.permission.with_untracked(|pending| {
        pending.as_ref().map(|pending| Interaction::Approval {
            request_id: pending.request_id.clone(),
            tool: pending.tool_name.clone(),
            summary: pending.summary.clone(),
        })
    });
    let queued = model.queued.with_untracked(|queue| queue.clone());
    View::Conversation {
        session,
        messages,
        interaction,
        queued,
        controls: controls(model),
        has_more,
        truncated,
        capabilities: CAPABILITIES,
    }
}

pub(super) fn history(model: SessionModel, before: u64) -> View {
    let count = model.items.with_untracked(Vec::len);
    let end = (before.saturating_sub(1) as usize).min(count);
    let mut truncated = false;
    let mut remaining = TEXT_BUDGET;
    let (messages, has_more) = page(model, (0..end).rev(), &mut remaining, &mut truncated);
    View::History {
        session: model.id,
        messages,
        has_more,
        truncated,
    }
}
