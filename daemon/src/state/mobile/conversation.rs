//! Phone conversation and history projection within the relay frame budget.

use super::CAPABILITIES;
use super::view::{controls, label, summary};

use crate::agent::reducer::{NoticeTone as DesktopTone, ToolStatus as DesktopToolStatus};
use crate::state::{ItemData, SessionModel, Store, tool_action_text};
use peno_link::app::{
    Interaction, MAX_FRAME_BYTES, Message, NoticeTone, Problem, QueuedPrompt, ToolStatus, Update,
    View,
};

// Fixed JSON fields, punctuation and the separator. Variable text is charged separately.
pub(super) const MESSAGE_OVERHEAD: usize = 192;

// Walk from the streaming end, charging JSON escapes without allocating an
// encoded copy. The remaining frame budget bounds one item's text.
fn message_tail<'a>(text: &'a str, remaining: &mut usize) -> &'a str {
    let size = take_text(text.chars().rev(), remaining);
    &text[text.len() - size..]
}

fn take_text(chars: impl Iterator<Item = char>, remaining: &mut usize) -> usize {
    let mut size = 0;
    for ch in chars {
        let cost = match ch {
            '"' | '\\' | '\n' | '\r' | '\t' | '\u{08}' | '\u{0c}' => 2,
            '\0'..='\u{1f}' => 6,
            _ => ch.len_utf8(),
        };
        if cost > *remaining {
            break;
        }
        *remaining -= cost;
        size += ch.len_utf8();
    }
    size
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
        ItemData::ModelSwitch { .. } => true,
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
                    if !body.is_empty() {
                        body.push('\n');
                    }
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
            Message::User {
                id,
                text,
                thumbnails,
            }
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
        ItemData::Tool(tool) => {
            let name = label(&tool.name, truncated);
            if take_text(name.chars(), remaining) < name.len() {
                return Built::Full;
            }
            let action = tool_action_text(&tool.name, &tool.input);
            // The wire field predates expandable rows. Keep the command's start
            // and the output's tail if this step alone exceeds a whole page.
            let size = take_text(action.chars(), remaining);
            *truncated |= size < action.len();
            Message::Tool {
                id,
                name,
                summary: action[..size].to_owned(),
                status: tool.status.into(),
                output: tool
                    .result
                    .as_deref()
                    .filter(|output| !output.trim().is_empty())
                    .map(|output| clipped(output, remaining, truncated)),
            }
        }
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
        ItemData::ModelSwitch { from, to } => Message::Notice {
            id,
            text: clipped(
                &peno_chat_presentation::model_switch_notice(from, to),
                remaining,
                truncated,
            ),
            tone: NoticeTone::Info,
        },
    };
    Built::Message(message)
}

fn clipped(text: &str, remaining: &mut usize, truncated: &mut bool) -> String {
    let tail = message_tail(text, remaining);
    *truncated |= tail.len() < text.len();
    tail.to_owned()
}

// History is keyed by message ID. Only clip the first item on an otherwise
// empty page; a partial older message would make the missing text unreachable.
pub(super) fn page_message(
    index: usize,
    data: &ItemData,
    remaining: &mut usize,
    truncated: &mut bool,
    first: bool,
) -> Built {
    let mut clipped = false;
    let built = build_message(index, data, remaining, &mut clipped);
    if clipped && !first {
        return Built::Full;
    }
    *truncated |= clipped;
    built
}

// Charge the actual controls, queue and session header, not a fixed estimate.
fn page(model: SessionModel, end: usize, header: View) -> View {
    let mut update = Update {
        reply: u64::MAX,
        view: header,
    };
    let header_size = serde_json::to_vec(&update)
        .expect("serialize page header")
        .len();
    let mut remaining = MAX_FRAME_BYTES.saturating_sub(header_size);
    if remaining < MESSAGE_OVERHEAD {
        return View::Error {
            reason: Problem::Unavailable,
        };
    }
    let (View::Conversation {
        messages,
        truncated,
        has_more,
        ..
    }
    | View::History {
        messages,
        truncated,
        has_more,
        ..
    }) = &mut update.view
    else {
        unreachable!()
    };
    model.items.with_untracked(|items| {
        for (index, slot) in items.iter().take(end).enumerate().rev() {
            let built = slot.data.with_untracked(|data| {
                page_message(index, data, &mut remaining, truncated, messages.is_empty())
            });
            match built {
                Built::Skip => continue,
                Built::Message(message) => messages.push(message),
                Built::Full => {
                    *has_more = true;
                    break;
                }
            }
        }
    });
    messages.reverse();
    update.view
}

pub(super) fn conversation(store: Store, model: SessionModel) -> View {
    let mut truncated = false;
    let session = summary(store, model, &mut truncated);
    let interaction = model.permission.with_untracked(|pending| {
        pending.as_ref().map(|pending| Interaction::Approval {
            request_id: pending.request_id.clone(),
            tool: pending.tool_name.clone(),
            summary: pending.summary.clone(),
        })
    });
    let queued = model.queue.with_untracked(|queue| {
        queue
            .iter()
            .map(|item| QueuedPrompt {
                id: item.id,
                text: item.display_text(),
                attachment_count: item.attachments.len(),
            })
            .collect()
    });
    let queue_paused = model.queue_paused.get_untracked();
    let can_steer = store.can_steer_session(&model);
    let steering_id = store.steering_id(model.id);
    let steer_interrupts = model.meta.with_untracked(|meta| {
        crate::agent::provider::provider(meta.provider).steer_mode()
            == crate::agent::provider::SteerMode::FireAndForget
    });
    let header = View::Conversation {
        session,
        messages: Vec::new(),
        interaction,
        queued,
        queue_paused,
        can_steer,
        steering_id,
        steer_interrupts,
        controls: Box::new(controls(store, model)),
        has_more: false,
        truncated,
        capabilities: CAPABILITIES,
    };
    page(model, usize::MAX, header)
}

pub(super) fn history(model: SessionModel, before: u64) -> View {
    let header = View::History {
        session: model.id,
        messages: Vec::new(),
        has_more: false,
        truncated: false,
    };
    page(model, before.saturating_sub(1) as usize, header)
}
