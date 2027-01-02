//! The TSX conversation timeline bridge: Rust owns the message list, disclosure
//! state, presentation labels and attachment preview selection; TSX owns the
//! virtualized list and its cells, subscribing per row key so a streaming delta
//! only pushes the affected row.

use super::*;
use crate::i18n::process_labels;
use crate::ui::process::{Header, Indicator, Kind};
use peno_chat_presentation::{
    PREVIEW_STEPS, ToolAction, effective_open, group_live, message_preview,
};
use std::cell::RefCell;

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct TimelineMeta {
    /// Stable key across the session's lifetime.
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct TimelineIndex {
    /// Rows in reading order. Streaming text never changes this index.
    pub rows: Vec<TimelineMeta>,
    /// Earlier messages are being paged in.
    pub loading_older: bool,
    pub loading_label: String,
    /// The conversation is pinned.
    pub pinned: bool,
    pub pinned_label: String,
    /// A waiting status belongs at the end of the list.
    pub waiting: bool,
    pub waiting_label: String,
    /// The conversation is still loading its history.
    pub loading_conversation: bool,
    pub loading_conversation_label: String,
    /// Title of the empty conversation state.
    pub empty_title: String,
    /// Optional offline hint under the empty title.
    pub empty_hint: String,
    /// Provider name for the empty state and agent headings.
    pub agent_name: String,
    /// Provider mark as SVG markup with `currentColor`, or empty for the fallback.
    pub agent_mark: String,
    /// Localized copy label.
    pub copy_label: String,
    /// Localized copied confirmation.
    pub copied_label: String,
    /// Localized copy-message label.
    pub copy_message_label: String,
    /// Localized copy-code label.
    pub copy_code_label: String,
    /// Localized fallback title for an untitled code block.
    pub code_label: String,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct AttachmentCardView {
    /// Stable attachment identifier.
    pub id: String,
    /// File name.
    pub name: String,
    /// Formatted size.
    pub size: String,
    /// Image data URI, when there is a thumbnail.
    pub image: Option<String>,
    /// Accessibility label of the preview card.
    pub label: String,
    /// Accessibility label of the remove action, when a draft attachment.
    pub remove_label: String,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct UserMessageView {
    /// Caption shown below attachment cards.
    pub caption: String,
    /// Attachment cards in order.
    pub attachments: Vec<AttachmentCardView>,
    /// Text copied by the message copy button.
    pub copy_text: String,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct AssistantMessageView {
    /// Markdown source.
    pub markdown: String,
    /// The assistant message is still streaming.
    pub streaming: bool,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NoticeView {
    /// Notice text.
    pub text: String,
    /// `info`, `warning` or `error`.
    pub tone: String,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct StepView {
    /// Stable key.
    pub key: String,
    /// `tool` or `thinking`.
    pub kind: String,
    /// Header label.
    pub title: String,
    /// Accessibility label.
    pub accessible: String,
    /// `running`, `awaiting`, `failed`, `stopped`, `thinking` or `done`.
    pub indicator: String,
    /// A tool command with a terminal presentation.
    pub terminal: bool,
    /// Header has expandable detail.
    pub can_toggle: bool,
    /// Detail disclosure is open.
    pub open: bool,
    /// Pretty-printed tool input.
    pub action: String,
    /// Tool result output.
    pub output: String,
    /// Thinking text.
    pub thinking: String,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ProcessGroupView {
    /// Stable key.
    pub key: String,
    /// Header title.
    pub title: String,
    /// Header detail.
    pub detail: String,
    /// Accessibility label.
    pub accessible: String,
    /// `approval`, `running`, `failed`, `stopped` or `done`.
    pub indicator: String,
    /// A step failed or awaits approval.
    pub alert: bool,
    /// The header can be toggled.
    pub can_toggle: bool,
    /// Group detail is open.
    pub open: bool,
    /// One-line previews when folded and live.
    pub preview: Vec<String>,
    /// Steps shown when open.
    pub steps: Vec<StepView>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct TimelineRowView {
    /// Stable key.
    pub key: String,
    /// This row starts a response group with an agent heading.
    pub heading: bool,
    /// Top padding in points.
    pub top: f32,
    /// Bottom padding in points.
    pub bottom: f32,
    /// User bubble body.
    pub user: Option<UserMessageView>,
    /// Assistant Markdown body.
    pub assistant: Option<AssistantMessageView>,
    /// Notice line.
    pub notice: Option<NoticeView>,
    /// Model-switch divider label.
    pub model_switch: Option<String>,
    /// Copied text of a settled reply footer.
    pub copy_reply: Option<String>,
    /// Multi-step process group.
    pub group: Option<ProcessGroupView>,
    /// Single thinking or tool step.
    pub step: Option<StepView>,
}

/// The conversation timeline's index, rows and commands.
#[module]
pub struct Timeline;

#[module]
impl Timeline {
    /// The lightweight row index. Streaming updates never change it.
    pub fn state(_cx: &mut ModuleCx) -> Memo<TimelineIndex> {
        let chat = chat();
        computed(move || {
            let rows = chat.timeline_rows.with(|items| {
                items
                    .iter()
                    .map(|r| TimelineMeta {
                        key: r.id.to_string(),
                    })
                    .collect()
            });
            let offline_empty = chat.phase.get() != Phase::Online
                && chat.current.with(Option::is_some)
                && chat.messages.with(Vec::is_empty);
            let title = if offline_empty {
                tr("No saved messages", "没有已保存的消息").to_owned()
            } else if chat.writable() {
                let agent = chat
                    .current
                    .with(|s| s.as_ref().map(|s| s.agent.clone()).unwrap_or_default());
                if agent.is_empty() {
                    tr("Start a session", "开始会话").to_owned()
                } else {
                    i18n::start_chat_with(&agent)
                }
            } else {
                i18n::no_messages().to_owned()
            };
            let agent = chat
                .current
                .with(|s| s.as_ref().map(|s| s.agent.clone()).unwrap_or_default());
            TimelineIndex {
                rows,
                loading_older: chat.loading_older.get() && chat.pending.get(),
                loading_label: tr("Loading earlier messages…", "正在加载更早消息…").to_owned(),
                pinned: chat.current.with(|s| s.as_ref().is_some_and(|s| s.pinned)),
                pinned_label: tr("Pinned", "已置顶").to_owned(),
                waiting: chat.show_turn_waiting(),
                waiting_label: if chat.sending.get() {
                    tr("Sending…", "正在发送…").to_owned()
                } else {
                    tr("Working…", "处理中…").to_owned()
                },
                loading_conversation: chat.loading_conversation(),
                loading_conversation_label: tr("Loading conversation…", "正在加载会话…").to_owned(),
                empty_title: title,
                empty_hint: if offline_empty {
                    tr(
                        "Open this session while connected to save its messages.",
                        "连接桌面端后打开此会话即可保存消息。",
                    )
                    .to_owned()
                } else {
                    String::new()
                },
                agent_name: if agent.trim().is_empty() {
                    tr("Assistant", "智能体").to_owned()
                } else {
                    agent
                },
                agent_mark: agent_mark(chat),
                copy_label: tr("Copy", "复制").to_owned(),
                copied_label: tr("Copied", "已复制").to_owned(),
                copy_message_label: tr("Copy message", "复制消息").to_owned(),
                copy_code_label: tr("Copy code", "复制代码").to_owned(),
                code_label: tr("Code", "代码").to_owned(),
            }
        })
    }

    /// One row's live data. Cached per stable key so a delta to one message
    /// only pushes that cell's data into TSX.
    pub fn row(key: String, _cx: &mut ModuleCx) -> Memo<TimelineRowView> {
        row_memo(key.parse::<u64>().unwrap_or(u64::MAX))
    }

    /// Toggles a multi-step process group's disclosure.
    pub fn toggle_group(key: String, _cx: &mut ModuleCx) {
        let id = key.parse::<u64>().unwrap_or(u64::MAX);
        if row_by_id(id).is_some() {
            let chat = chat();
            let next = !chat
                .expanded
                .with(|s| s.groups.get(&id).copied().unwrap_or(false));
            chat.set_disclosure(next, |state| {
                state.groups.insert(id, next);
            });
        }
    }

    /// Toggles one thinking or tool step's detail disclosure.
    pub fn toggle_step(key: String, _cx: &mut ModuleCx) {
        let id = key.parse::<u64>().unwrap_or(u64::MAX);
        if chat()
            .messages
            .with(|items| items.iter().any(|m| message_id(m) == id))
        {
            let chat = chat();
            let next = !chat
                .expanded
                .with(|s| s.steps.get(&id).copied().unwrap_or(false));
            chat.set_disclosure(next, |state| {
                state.steps.insert(id, next);
            });
        }
    }

    /// Opens an attachment card shown in a user message bubble.
    pub fn open_attachment(key: String, index: u32, _cx: &mut ModuleCx) {
        let id = key.parse::<u64>().unwrap_or(u64::MAX);
        let chat = chat();
        let message = chat
            .messages
            .with(|items| items.iter().find(|m| message_id(m) == id).cloned());
        let (_, files) = chat.previews.bubble_files(message);
        if let Some(file) = files.get(index as usize).cloned() {
            dismiss_keyboard();
            chat.previews.selected.set(Some(file));
        }
    }

    /// Loads earlier messages when the list reaches its start.
    pub fn load_older(_cx: &mut ModuleCx) {
        chat().load_older();
    }
}

fn agent_mark(chat: Chat) -> String {
    let (id, name) = chat.current.with(|current| {
        current
            .as_ref()
            .map(|s| (s.agent_id.clone(), s.agent.clone()))
            .unwrap_or_default()
    });
    peno_provider_icons::for_agent(id.as_deref(), &name)
        .map(str::to_owned)
        .unwrap_or_default()
}

fn row_by_id(id: u64) -> Option<rows::TimelineRow> {
    chat()
        .timeline_rows
        .with(|rows| rows.iter().find(|row| row.id == id).copied())
}

fn row_memo(id: u64) -> Memo<TimelineRowView> {
    let slot = global::<RefCell<HashMap<u64, Memo<TimelineRowView>>>>();
    if let Some(memo) = slot.with(|map| map.borrow().get(&id).copied()) {
        return memo;
    }
    let chat = chat();
    let (_, memo) = create_root(move || computed(move || row_view(chat, id)));
    slot.with(|map| {
        map.borrow_mut().insert(id, memo);
    });
    memo
}

fn indicator_name(indicator: Indicator) -> &'static str {
    match indicator {
        Indicator::Done => "done",
        Indicator::Thinking => "thinking",
        Indicator::Running => "running",
        Indicator::Approval => "awaiting",
        Indicator::Failed => "failed",
        Indicator::Stopped => "stopped",
    }
}

fn header_group(header: &Header) -> ProcessGroupView {
    ProcessGroupView {
        key: String::new(),
        title: header.title.clone(),
        detail: header.detail.clone().unwrap_or_default(),
        accessible: header.accessible.clone(),
        indicator: indicator_name(header.indicator).to_owned(),
        alert: header.alert,
        can_toggle: header.can_toggle,
        open: false,
        preview: vec![],
        steps: vec![],
    }
}

fn step_view(chat: Chat, message: &Message) -> StepView {
    let header = rows::step_header(&Some(message.clone()));
    let id = message_id(message);
    let terminal = header.kind == Kind::Tool(ToolAction::Run);
    let open = header.can_toggle
        && chat
            .expanded
            .with(|s| s.steps.get(&id).copied())
            .unwrap_or_else(|| terminal && header.indicator == Indicator::Running);
    let mut action = String::new();
    let mut output = String::new();
    let mut thinking = String::new();
    match message {
        Message::Tool {
            summary,
            output: result,
            ..
        } => {
            action = summary.clone();
            output = result.clone().unwrap_or_default();
        }
        Message::Thinking { text, .. } => thinking = text.clone(),
        _ => {}
    }
    StepView {
        key: id.to_string(),
        kind: if matches!(header.kind, Kind::Tool(_)) {
            "tool"
        } else {
            "thinking"
        }
        .to_owned(),
        title: header.title,
        accessible: header.accessible,
        indicator: indicator_name(header.indicator).to_owned(),
        terminal,
        can_toggle: header.can_toggle,
        open,
        action,
        output,
        thinking,
    }
}

fn preview_label(message: &Message, labels: &peno_chat_presentation::ProcessLabels) -> String {
    match message {
        Message::Thinking {
            text,
            streaming,
            duration_ms,
            ..
        } => message_preview(text).unwrap_or_else(|| labels.thinking(*streaming, *duration_ms)),
        Message::Tool {
            name,
            summary,
            status,
            ..
        } => labels.tool(name, summary, *status),
        _ => String::new(),
    }
}

fn settled_reply(chat: Chat, row: &rows::TimelineRow) -> Option<String> {
    let reply = row.reply?;
    if reply.trailing
        && chat
            .current
            .with(|s| s.as_ref().is_some_and(|s| s.status != Status::Idle))
    {
        return None;
    }
    let text = chat.messages.with(|items| {
        if !matches!(
            items.get(reply.last),
            Some(Message::Assistant {
                streaming: false,
                ..
            })
        ) {
            return None;
        }
        let prose = reply.prose(items).collect::<Vec<_>>().join("\n\n");
        (!prose.is_empty()).then_some(prose)
    })?;
    Some(text)
}

fn row_view(chat: Chat, id: u64) -> TimelineRowView {
    let mut view = TimelineRowView {
        key: id.to_string(),
        heading: false,
        top: 0.,
        bottom: 0.,
        user: None,
        assistant: None,
        notice: None,
        model_switch: None,
        copy_reply: None,
        group: None,
        step: None,
    };
    let Some(row) = row_by_id(id) else {
        return view;
    };
    let messages = chat
        .messages
        .with(|items| items.get(row.start..row.end).unwrap_or_default().to_vec());
    let Some(first) = messages.first() else {
        return view;
    };
    view.heading = row.heading;
    view.top = match first {
        Message::User { .. } | Message::Assistant { .. } => 20.,
        Message::Notice { .. } => 8.,
        _ => 0.,
    };
    view.bottom = match first {
        Message::User { .. } => 20.,
        Message::Notice { .. } => 8.,
        _ => 0.,
    };
    if messages.len() > 1 {
        let mut stats = rows::group_stats(&messages);
        let turn_active = chat.current.with(|current| {
            current
                .as_ref()
                .is_some_and(|s| matches!(s.status, Status::Running | Status::Approval))
        });
        let trailing = row.end == chat.messages.with(Vec::len);
        let live = group_live(turn_active, trailing);
        stats.active |= live;
        let header = rows::group_header(&stats);
        let fold = chat.expanded.with(|state| state.groups.get(&id).copied());
        let open = effective_open(fold, stats.awaiting > 0);
        let mut group = header_group(&header);
        group.key = id.to_string();
        group.open = open;
        if !open && live {
            let labels = process_labels();
            group.preview = messages
                .iter()
                .rev()
                .take(PREVIEW_STEPS)
                .rev()
                .map(|message| preview_label(message, &labels))
                .collect();
        } else if open {
            group.steps = messages
                .iter()
                .map(|message| step_view(chat, message))
                .collect();
        }
        view.group = Some(group);
    } else {
        match first {
            Message::User { text, .. } => {
                let (caption, files) = chat.previews.bubble_files(Some(first.clone()));
                view.user = Some(UserMessageView {
                    caption,
                    attachments: files
                        .iter()
                        .map(|file| AttachmentCardView {
                            id: id.to_string(),
                            name: file.name.clone(),
                            size: file.size.clone(),
                            image: file.image.as_ref().map(|src| src.to_string()),
                            label: crate::i18n::attachment_action(&file.name, file.image.is_some()),
                            remove_label: crate::i18n::remove_file(&file.name),
                        })
                        .collect(),
                    copy_text: text.clone(),
                });
            }
            Message::Assistant {
                text, streaming, ..
            } => {
                view.assistant = Some(AssistantMessageView {
                    markdown: text.clone(),
                    streaming: *streaming,
                });
            }
            Message::Thinking { .. } | Message::Tool { .. } => {
                view.step = Some(step_view(chat, first));
            }
            Message::Notice { text, tone, .. } => {
                if let Some(label) = rows::model_switch(&Some(first.clone())) {
                    view.model_switch = Some(label);
                } else {
                    view.notice = Some(NoticeView {
                        text: text.clone(),
                        tone: match tone {
                            NoticeTone::Warning => "warning",
                            NoticeTone::Error => "error",
                            _ => "info",
                        }
                        .to_owned(),
                    });
                }
            }
        }
    }
    view.copy_reply = settled_reply(chat, &row);
    view
}

pub(crate) fn register(registry: &mut Registry) {
    registry.module::<Timeline>();
}
