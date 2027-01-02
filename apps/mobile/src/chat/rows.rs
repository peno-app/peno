use super::*;
use crate::i18n::{process_labels, tool_description};
#[cfg(test)]
use crate::ui::process;
use crate::ui::process::{Header, Indicator, Kind};
#[cfg(test)]
use nsh_base::text_view::{
    Block, CodeBlock, Document, TextViewClasses, TextViewPart, TextViewParts,
};
#[cfg(test)]
use peno_chat_presentation::{
    PREVIEW_STEPS, ToolAction, effective_open, group_live, message_preview,
};
use peno_chat_presentation::{ProcessStats, ProcessStep, row_spans, tool_action};

#[derive(Clone, Default, PartialEq)]
pub(super) struct Disclosures {
    pub(super) steps: HashMap<u64, bool>,
    pub(super) groups: HashMap<u64, bool>,
}

impl Chat {
    pub(super) fn set_disclosure(self, open: bool, update: impl FnOnce(&mut Disclosures)) {
        // Expanding an existing row is not incoming content. Skip end-following
        // for this layout commit only, even if the tapped cell is recycled.
        if open {
            self.opening_disclosure.set(true);
            self.owner
                .run(|| after_answer(move || self.opening_disclosure.set(false)));
        }
        self.expanded.update(update);
    }
}

#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum MessageKind {
    User,
    Assistant,
    Thinking,
    Tool,
    Notice,
}

#[cfg(test)]
impl MessageKind {
    fn of(message: &Message) -> Self {
        match message {
            Message::User { .. } => Self::User,
            Message::Assistant { .. } => Self::Assistant,
            Message::Thinking { .. } => Self::Thinking,
            Message::Tool { .. } => Self::Tool,
            Message::Notice { .. } => Self::Notice,
        }
    }
}

/// A process can precede the first prose or follow the last. Keep those cells
/// independently keyed, but give the turn one heading and one reply footer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct TimelineRow {
    pub id: u64,
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) heading: bool,
    pub(super) reply: Option<Reply>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Reply {
    pub(super) first: usize,
    pub(super) last: usize,
    pub(super) trailing: bool,
}

impl Reply {
    pub(super) fn prose<'a>(&self, messages: &'a [Message]) -> impl Iterator<Item = &'a str> {
        messages
            .get(self.first..=self.last)
            .unwrap_or_default()
            .iter()
            .filter_map(|item| match item {
                Message::Assistant {
                    text,
                    streaming: false,
                    ..
                } if !text.trim().is_empty() => Some(text.as_str()),
                _ => None,
            })
    }
}

pub(super) fn project(messages: &[Message]) -> Vec<TimelineRow> {
    let process = messages
        .iter()
        .map(|m| matches!(m, Message::Thinking { .. } | Message::Tool { .. }));
    let mut rows = Vec::<TimelineRow>::new();
    let mut last_response: Option<usize> = None;
    let mut prose: Option<Reply> = None;
    for (start, end) in row_spans(process) {
        let message = &messages[start];
        let mut heading = false;
        match message {
            Message::User { .. } => {
                if let Some(index) = last_response.take() {
                    rows[index].reply = prose.take();
                }
            }
            Message::Notice { .. } => {}
            _ => {
                heading = last_response.replace(rows.len()).is_none();
                if matches!(message, Message::Assistant { .. }) {
                    prose
                        .get_or_insert(Reply {
                            first: start,
                            last: start,
                            trailing: false,
                        })
                        .last = start;
                }
            }
        }
        rows.push(TimelineRow {
            id: message_id(message),
            start,
            end,
            heading,
            reply: None,
        });
    }
    if let (Some(index), Some(reply)) = (last_response, prose) {
        rows[index].reply = Some(Reply {
            trailing: true,
            ..reply
        });
    }
    rows
}

#[cfg(test)]
fn markdown_options(streaming: bool) -> MarkdownOptions {
    MarkdownOptions {
        streaming,
        math: false,
        html: false,
        ..Default::default()
    }
}

#[cfg(test)]
pub(super) fn timeline_row(chat: Chat, row: Memo<Option<TimelineRow>>) -> impl IntoElement {
    let group = computed(move || row.get().is_some_and(|r| r.end - r.start > 1));
    let reply = computed(move || row.get().and_then(|r| r.reply));
    let settled = move || {
        let Some(reply) = reply.get() else {
            return false;
        };
        if reply.trailing
            && chat
                .current
                .with(|s| s.as_ref().is_some_and(|s| s.status != Status::Idle))
        {
            return false;
        }
        chat.messages.with(|items| {
            matches!(
                items.get(reply.last),
                Some(Message::Assistant {
                    streaming: false,
                    ..
                })
            ) && reply.prose(items).next().is_some()
        })
    };
    // Scope transient copy feedback to the reply, not the recycled list cell.
    let footer = computed(move || row.get().filter(|_| settled()).map(|r| r.id));
    view()
        .w_full()
        .px_5()
        .child(when(
            move || row.get().is_some_and(|r| r.heading),
            move || agent_heading(chat),
        ))
        .child(
            when(group, move || group_row(chat, row)).otherwise(move || {
                let item = computed(move || {
                    let index = row.get()?.start;
                    chat.messages.with(|items| items.get(index).cloned())
                });
                message_row(item, chat)
            }),
        )
        .child(dynamic(move || {
            let id = footer.get()?;
            Some(
                view()
                    .key(id.to_string())
                    .flex_row()
                    .pt_3()
                    .pb_2()
                    .child(process::copy_button("chat-copy-reply", false, move || {
                        let Some(reply) = reply.get_untracked() else {
                            return String::new();
                        };
                        chat.messages.with_untracked(|items| {
                            reply.prose(items).collect::<Vec<_>>().join("\n\n")
                        })
                    })),
            )
        }))
}

pub(super) fn group_stats(messages: &[Message]) -> ProcessStats {
    let labels = process_labels();
    let mut stats = ProcessStats::default();
    for message in messages {
        let step = match message {
            Message::Thinking { streaming, .. } => ProcessStep::Thinking {
                streaming: *streaming,
            },
            Message::Tool {
                name,
                summary,
                status,
                ..
            } => ProcessStep::tool(name, *status, || labels.tool(name, summary, *status)),
            _ => continue,
        };
        stats.record(step, labels);
    }
    stats
}

pub(super) fn group_header(stats: &ProcessStats) -> Header {
    let labels = process_labels();
    let title = labels.group_title(stats);
    // A snapshot has per-thought durations, not the wall-clock span of the group.
    let detail = labels.group_detail(stats, None);
    let accessible = if detail.is_empty() {
        title.clone()
    } else {
        format!("{title} — {detail}")
    };
    let indicator = if stats.awaiting > 0 {
        Indicator::Approval
    } else if stats.active {
        Indicator::Running
    } else if stats.failed > 0 {
        Indicator::Failed
    } else if stats.interrupted > 0 {
        Indicator::Stopped
    } else {
        Indicator::Done
    };
    Header {
        kind: Kind::Group,
        title,
        detail: (!detail.is_empty()).then_some(detail),
        accessible,
        indicator,
        alert: stats.failed > 0 || stats.awaiting > 0,
        can_toggle: stats.awaiting == 0,
    }
}

#[cfg(test)]
fn group_row(chat: Chat, row: Memo<Option<TimelineRow>>) -> impl IntoElement {
    let stats = computed(move || {
        let Some(row) = row.get() else {
            return ProcessStats::default();
        };
        chat.messages
            .with(|messages| group_stats(messages.get(row.start..row.end).unwrap_or_default()))
    });
    let live = computed(move || {
        let turn_active = chat.current.with(|current| {
            current
                .as_ref()
                .is_some_and(|session| matches!(session.status, Status::Running | Status::Approval))
        });
        let trailing = row
            .get()
            .is_some_and(|r| r.end == chat.messages.with(Vec::len));
        group_live(turn_active, trailing)
    });
    let header = computed(move || {
        let mut stats = stats.get();
        stats.active |= live.get();
        group_header(&stats)
    });
    let open = computed(move || {
        let fold = row.get().and_then(|row| {
            chat.expanded
                .with(|state| state.groups.get(&row.id).copied())
        });
        stats.with(|s| effective_open(fold, s.awaiting > 0))
    });
    let preview = when(
        move || !open.get() && live.get(),
        move || group_members(chat, row, true),
    );
    process::disclosure(
        "chat-process",
        header,
        open,
        move || {
            if let Some(row) = row.get_untracked() {
                let next = !open.get_untracked();
                chat.set_disclosure(next, |state| {
                    state.groups.insert(row.id, next);
                });
            }
        },
        group_members(chat, row, false),
        Some(preview.into_element()),
    )
}

#[cfg(test)]
fn group_members(chat: Chat, row: Memo<Option<TimelineRow>>, preview: bool) -> impl IntoElement {
    // Inline rows are keyed too: paging backward moves every member's source index.
    let members = computed(move || {
        let Some(row) = row.get() else { return vec![] };
        let start = if preview {
            row.start.max(row.end.saturating_sub(PREVIEW_STEPS))
        } else {
            row.start
        };
        chat.messages.with(|messages| {
            messages
                .get(start..row.end)
                .unwrap_or_default()
                .iter()
                .enumerate()
                .map(|(offset, message)| (message_id(message), start + offset))
                .collect::<Vec<_>>()
        })
    });
    let steps = each(
        members,
        |&(id, _)| id,
        move |member, _| {
            let item = computed(move || {
                let (id, index) = member.get();
                chat.messages
                    .with(|messages| messages.get(index).filter(|m| message_id(m) == id).cloned())
            });
            if preview {
                // A preview is read-only, not a second set of disclosure controls.
                process::preview_step(move || {
                    item.with(|item| match item {
                        Some(Message::Thinking {
                            text,
                            streaming,
                            duration_ms,
                            ..
                        }) => message_preview(text)
                            .unwrap_or_else(|| process_labels().thinking(*streaming, *duration_ms)),
                        Some(Message::Tool {
                            name,
                            summary,
                            status,
                            ..
                        }) => process_labels().tool(name, summary, *status),
                        _ => String::new(),
                    })
                })
                .into_element()
            } else {
                message_row(item, chat).into_element()
            }
        },
    );
    process::branch(
        view()
            .w_full()
            .when(preview, |v| v.test_id("chat-process-preview"))
            .child(steps),
    )
}

pub(super) fn step_header(item: &Option<Message>) -> Header {
    let labels = process_labels();
    match item {
        Some(Message::Tool {
            name,
            summary,
            status,
            output,
            ..
        }) => {
            let title = labels.tool(name, summary, *status);
            let indicator = match status {
                ToolStatus::Running => Indicator::Running,
                ToolStatus::AwaitingPermission => Indicator::Approval,
                ToolStatus::Denied | ToolStatus::Interrupted => Indicator::Stopped,
                ToolStatus::Done => Indicator::Done,
                ToolStatus::Failed => Indicator::Failed,
            };
            Header {
                kind: Kind::Tool(tool_action(name)),
                accessible: tool_description(name, &title, *status),
                title,
                detail: None,
                indicator,
                alert: matches!(indicator, Indicator::Failed | Indicator::Approval),
                can_toggle: !summary.trim().is_empty()
                    || output.as_ref().is_some_and(|s| !s.trim().is_empty()),
            }
        }
        _ => {
            let (streaming, duration, can_toggle) = match item {
                Some(Message::Thinking {
                    streaming,
                    duration_ms,
                    text,
                    ..
                }) => (*streaming, *duration_ms, !text.trim().is_empty()),
                _ => (false, None, false),
            };
            let title = labels.thinking(streaming, duration);
            Header {
                kind: Kind::Thought,
                accessible: if streaming {
                    labels.thinking_progress().to_owned()
                } else {
                    title.clone()
                },
                title,
                detail: None,
                indicator: if streaming {
                    Indicator::Thinking
                } else {
                    Indicator::Done
                },
                alert: false,
                can_toggle,
            }
        }
    }
}

#[cfg(test)]
fn step_row(row: Memo<Option<Message>>, chat: Chat, tool: bool) -> impl IntoElement {
    let header = computed(move || row.with(step_header));
    let terminal = computed(move || header.with(|h| h.kind == Kind::Tool(ToolAction::Run)));
    let id = computed(move || row.with(|m| m.as_ref().map(message_id)));
    let open = computed(move || {
        // Live commands show their output until folded; never carry a cell's choice to another step.
        header.with(|h| h.can_toggle)
            && id.get().is_some_and(|id| {
                chat.expanded
                    .with(|s| s.steps.get(&id).copied())
                    .unwrap_or_else(|| {
                        terminal.get() && header.with(|h| h.indicator == Indicator::Running)
                    })
            })
    });
    let content = if tool {
        let output = computed(move || {
            row.with(|m| match m {
                Some(Message::Tool {
                    output: Some(text), ..
                }) => text.clone(),
                _ => String::new(),
            })
        });
        // Unlike the one-line header, the action keeps its original formatting.
        let action = computed(move || {
            row.with(|m| match m {
                Some(Message::Tool { summary, .. }) => summary.clone(),
                _ => String::new(),
            })
        });
        view()
            .w_full()
            .gap_4()
            .child(when(
                move || action.with(|s| !s.trim().is_empty()),
                move || {
                    text(move || action.get())
                        .font_family("monospace")
                        .text_sm()
                        .line_height(px(21.))
                        .selectable(true)
                        .text_color(move || if terminal.get() { IVORY } else { INK })
                },
            ))
            .child(when(
                move || output.with(|s| !s.trim().is_empty()),
                move || {
                    text(move || output.get())
                        .font_family("monospace")
                        .text_sm()
                        .line_height(px(21.))
                        .selectable(true)
                        .text_color(move || {
                            let failed = header.with(|h| h.indicator == Indicator::Failed);
                            if terminal.get() {
                                if failed {
                                    AdaptiveColor::from(RED.dark)
                                } else {
                                    INVERSE_AMBER
                                }
                            } else if failed {
                                RED
                            } else {
                                INK
                            }
                        })
                },
            ))
            .into_element()
    } else {
        text(move || {
            row.with(|m| match m {
                Some(Message::Thinking { text, .. }) => text.clone(),
                _ => String::new(),
            })
        })
        .selectable(true)
        .text_sm()
        .line_height(px(21.))
        .text_color(MUTED)
        .into_element()
    };
    process::disclosure(
        if tool { "chat-tool" } else { "chat-thinking" },
        header,
        open,
        move || {
            if let Some(id) = id.get_untracked() {
                let next = !open.get_untracked();
                chat.set_disclosure(next, |s| {
                    s.steps.insert(id, next);
                });
            }
        },
        process::details(terminal, content),
        None,
    )
}

pub(super) fn agent_mark(chat: Chat, size: f32) -> impl IntoElement {
    let identity = computed(move || {
        chat.current.with(|current| {
            current
                .as_ref()
                .map(|s| (s.agent_id.clone(), s.agent.clone()))
                .unwrap_or_default()
        })
    });
    view()
        .size(px(size))
        .flex_none()
        .accessibility_elements_hidden(true)
        .child(dynamic(move || {
            let (id, name) = identity.get();
            match peno_provider_icons::for_agent(id.as_deref(), &name).map(ImageSrc::svg_markup) {
                Some(src) => svg(src).size(px(size)).text_color(INK).into_element(),
                None => icon(crate::ui::ICON_SPARK, size, BLUE).into_element(),
            }
        }))
}

#[cfg(test)]
fn code_body(code: CodeBlock) -> impl IntoElement {
    nsh_base::text_view()
        .w_full()
        .document(Document::new(vec![Block::CodeBlock(code)]))
        .selectable(true)
        .options(markdown_options(false))
        .classes(TextViewClasses {
            code_block: Some("border-0 rounded-none bg-transparent".into()),
            ..Default::default()
        })
}

#[cfg(test)]
fn compact_changes(source: &str) -> bool {
    !source.is_empty()
        && source.lines().enumerate().all(|(index, line)| {
            index < 10
                && line.starts_with(['+', '-'])
                && !line.starts_with("+++ ")
                && !line.starts_with("--- ")
        })
}

#[cfg(test)]
fn code_panel(code: &CodeBlock) -> impl IntoElement + use<> {
    // A fenced fragment isn't necessarily a complete patch. Keep the original selectable
    // code when DiffView cannot produce hunks, e.g. after a truncated history response.
    let diff = matches!(code.language.as_deref(), Some("diff" | "patch"));
    let patch = diff && code.code.contains("@@ -");
    let language = code
        .language
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| tr("Code", "代码"));
    let title = code
        .meta
        .as_deref()
        .and_then(|s| s.strip_prefix("title="))
        .map(|s| s.trim_matches('"'))
        .filter(|s| !s.is_empty())
        .or_else(|| {
            patch
                .then(|| code.code.lines().find_map(|line| line.strip_prefix("+++ ")))
                .flatten()
                .map(|s| s.strip_prefix("b/").unwrap_or(s))
        })
        .unwrap_or(language)
        .to_owned();
    let source = code.code.clone();
    let content = if diff && !patch && compact_changes(&code.code) {
        // A short +/- excerpt is not a unified patch. Preserve the exact source
        // for copying and leave context, metadata and larger patches to DiffView.
        view()
            .test_id("chat-change-excerpt")
            .w_full()
            .pb_2()
            .children(code.code.lines().map(|line| {
                let added = line.starts_with('+');
                text(line.to_owned())
                    .w_full()
                    .min_h(px(30.))
                    .px(px(14.))
                    .py_1()
                    .font_family("monospace")
                    .text_size(px(13.))
                    .line_height(px(22.))
                    .selectable(true)
                    .bg(if added { SUCCESS_BG } else { DANGER_BG })
                    .text_color(if added { GREEN } else { RED })
            }))
            .into_element()
    } else if patch {
        let fallback = signal(false);
        let code = code.clone();
        when(fallback, {
            let code = code.clone();
            move || code_body(code.clone())
        })
        .otherwise(move || {
            let lines = code.code.lines().count().clamp(4, 10);
            nsh_base::diff_view()
                .test_id("chat-patch")
                .w_full()
                .h(px(lines as f32 * 24.))
                .patch(code.code.clone())
                .layout(nsh_base::DiffLayout::Unified)
                .indicators(nsh_base::DiffIndicators::Classic)
                .line_numbers(false)
                .soft_wrap(true)
                .line_height(px(24.))
                .on_stats_change(move |stats: &nsh_base::DiffStats| fallback.set(stats.hunks == 0))
        })
        .into_element()
    } else {
        code_body(code.clone()).into_element()
    };
    view()
        .test_id("chat-code-block")
        .w_full()
        .rounded(px(14.))
        .overflow_hidden()
        .border_1()
        .border_color(BORDER)
        .bg(CODE_BG)
        .child(
            view()
                .flex_row()
                .items_center()
                .pl_4()
                .gap_3()
                .child(icon(ICON_FILE, 17., MUTED))
                .child(
                    text(title)
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family("monospace")
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(INK),
                )
                .child(process::copy_button("chat-copy-code", true, move || {
                    source.clone()
                })),
        )
        .child(content)
}

#[cfg(test)]
fn agent_heading(chat: Chat) -> impl IntoElement {
    view()
        .test_id("chat-assistant-agent")
        .w_full()
        .pt_5()
        .pb_1()
        .flex_row()
        .items_center()
        .gap_3()
        .child(agent_mark(chat, 26.))
        .child(
            text(move || {
                chat.current.with(|c| {
                    c.as_ref()
                        .map(|s| s.agent.clone())
                        .filter(|a| !a.trim().is_empty())
                        .unwrap_or_else(|| tr("Assistant", "智能体").to_owned())
                })
            })
            .flex_1()
            .min_w_0()
            .truncate()
            .text_base()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(INK),
        )
}

#[cfg(test)]
fn assistant(row: Memo<Option<Message>>) -> impl IntoElement {
    provide_context(
        TextViewParts::new()
            .part(TextViewPart::Link, |s| s.text_color(BLUE))
            .part(TextViewPart::Code, |s| s.bg(QUIET).text_color(INK))
            .part(TextViewPart::CodeBlock, |s| {
                s.bg(CODE_BG).border_color(BORDER).rounded(px(14.))
            })
            .part(TextViewPart::CodeBlockCode, |s| {
                s.text_size(px(13.)).line_height(px(20.)).text_color(INK)
            }),
    );
    let document_key = computed(move || {
        row.with(|message| match message {
            Some(Message::Assistant { id, streaming, .. }) => (*id, *streaming),
            _ => (0, false),
        })
    });
    let body = move || {
        row.with(|item| match item {
            Some(Message::Assistant { text, .. }) => text.clone(),
            _ => String::new(),
        })
    };
    view()
        .test_id("chat-assistant")
        .w_full()
        .child(dynamic(move || {
            let (id, live) = document_key.get();
            let document = nsh_base::text_view()
                .key(id.to_string())
                .w_full()
                .markdown(move || Some(SharedString::from(body())))
                .options(markdown_options(live))
                .selectable(true)
                .text_color(INK)
                .text_base()
                .line_height(px(24.));
            if live {
                // Keep incremental Markdown parsing on the streaming path, including code fences.
                document
                    .code_block_actions(vec![
                        TextViewCodeAction::new("copy").with_label(tr("Copy code", "复制代码")),
                    ])
                    .streaming_caret(view().w(px(2.)).h_4().bg(FOCUS))
            } else {
                document.render_code_block(code_panel)
            }
        }))
}

#[cfg(test)]
fn message_row(row: Memo<Option<Message>>, chat: Chat) -> impl IntoElement {
    let kind = computed(move || row.with(|item| item.as_ref().map(MessageKind::of)));
    view()
        .w_full()
        .pt(move || match kind.get() {
            Some(MessageKind::User | MessageKind::Assistant) => px(20.),
            Some(MessageKind::Notice) => px(8.),
            _ => px(0.),
        })
        .pb(move || match kind.get() {
            Some(MessageKind::User) => px(20.),
            Some(MessageKind::Notice) => px(8.),
            _ => px(0.),
        })
        .child(dynamic(move || match kind.get() {
            Some(MessageKind::User) => view()
                .w_full()
                .flex_col()
                .items_end()
                .child(
                    view()
                        .test_id("chat-user-bubble")
                        .px(px(18.))
                        .py_4()
                        .rounded(px(20.))
                        .bg(ACCENT_TINT)
                        .max_w(Percentage(0.88))
                        .child(dynamic(move || chat.previews.bubble(row.get()))),
                )
                .child(view().pt_2().child(process::copy_message_button(
                    "chat-copy-message",
                    move || {
                        row.with(|message| match message {
                            Some(Message::User { text, .. }) => text.clone(),
                            _ => String::new(),
                        })
                    },
                )))
                .into_element(),
            Some(MessageKind::Assistant) => assistant(row).into_element(),
            Some(MessageKind::Thinking) => step_row(row, chat, false).into_element(),
            Some(MessageKind::Tool) => step_row(row, chat, true).into_element(),
            Some(MessageKind::Notice) => dynamic(move || match row.with(model_switch) {
                Some(label) => model_switch_divider(label).into_element(),
                None => notice(row).into_element(),
            })
            .into_element(),
            None => view().into_element(),
        }))
}

/// The divider label when this row is a model-switch notice.
pub(super) fn model_switch(row: &Option<Message>) -> Option<String> {
    match row {
        Some(Message::Notice { text, .. }) => {
            peno_chat_presentation::parse_model_switch_notice(text).map(str::to_owned)
        }
        _ => None,
    }
}

#[cfg(test)]
fn model_switch_divider(label: String) -> impl IntoElement {
    let line = || view().h(px(1.)).flex_grow(1.).bg(BORDER);
    view()
        .test_id("chat-model-switch")
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(12.))
        .child(line())
        .child(text(label).text_sm().text_color(MUTED))
        .child(line())
}

#[cfg(test)]
fn notice(row: Memo<Option<Message>>) -> impl IntoElement {
    text(move || match row.get() {
        Some(Message::Notice { text, .. }) => text,
        _ => String::new(),
    })
    .selectable(true)
    .text_sm()
    .line_height(px(20.))
    .text_color(move || {
        row.with(|m| match m {
            Some(Message::Notice {
                tone: NoticeTone::Warning,
                ..
            }) => AMBER,
            Some(Message::Notice {
                tone: NoticeTone::Error,
                ..
            }) => RED,
            _ => MUTED,
        })
    })
}

#[cfg(test)]
mod tests;
