use super::*;
use crate::i18n::{process_labels, tool_description};
use crate::ui::process::{self, Header, Indicator};
use peno_chat_presentation::{
    PREVIEW_STEPS, ProcessStats, ProcessStep, effective_open, group_live, message_preview,
    row_spans,
};

#[derive(Clone, Default, PartialEq)]
pub(super) struct Disclosures {
    pub(super) steps: HashSet<u64>,
    pub(super) groups: HashMap<u64, bool>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MessageKind {
    User,
    Assistant,
    Thinking,
    Tool,
    Notice,
}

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

/// Only identity and bounds are structural. Neither streaming text nor a tool
/// changing status should replace a list cell or its disclosure controls.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct TimelineRow {
    pub id: u64,
    start: usize,
    end: usize,
}

pub(super) fn project(messages: &[Message]) -> Vec<TimelineRow> {
    let process = messages
        .iter()
        .map(|m| matches!(m, Message::Thinking { .. } | Message::Tool { .. }));
    row_spans(process)
        .into_iter()
        .map(|(start, end)| TimelineRow {
            id: message_id(&messages[start]),
            start,
            end,
        })
        .collect()
}

fn markdown_options() -> MarkdownOptions {
    MarkdownOptions {
        math: false,
        html: false,
        ..Default::default()
    }
}

pub(super) fn timeline_row(chat: Chat, row: Memo<Option<TimelineRow>>) -> impl IntoElement {
    let group = computed(move || row.get().is_some_and(|r| r.end - r.start > 1));
    view().w_full().px_4().child(
        when(group, move || group_row(chat, row)).otherwise(move || {
            let item = computed(move || {
                let index = row.get()?.start;
                chat.messages.with(|items| items.get(index).cloned())
            });
            message_row(item, chat.expanded, chat.previews, chat)
        }),
    )
}

fn group_stats(messages: &[Message]) -> ProcessStats {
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

fn group_header(stats: &ProcessStats) -> Header {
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
        title,
        detail: (!detail.is_empty()).then_some(detail),
        accessible,
        indicator,
        alert: stats.failed > 0 || stats.awaiting > 0,
        can_toggle: stats.awaiting == 0,
    }
}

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
            .is_some_and(|row| row.end == chat.messages.with(Vec::len));
        group_live(turn_active, trailing)
    });
    let header = computed(move || {
        stats.with(|s| {
            let mut s = s.clone();
            if live.get() {
                s.active = true;
            }
            group_header(&s)
        })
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
        move || group_preview(chat, row),
    );
    process::disclosure(
        "chat-process",
        header,
        open,
        move || {
            if let Some(row) = row.get_untracked() {
                let next = !open.get_untracked();
                chat.expanded.update(|state| {
                    state.groups.insert(row.id, next);
                });
            }
        },
        group_members(chat, row),
        Some(preview.into_element()),
    )
}

fn group_preview(chat: Chat, row: Memo<Option<TimelineRow>>) -> impl IntoElement {
    let members = computed(move || {
        let Some(row) = row.get() else { return vec![] };
        let start = row.start.max(row.end.saturating_sub(PREVIEW_STEPS));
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
    process::branch(
        view()
            .w_full()
            .flex_col()
            .test_id("chat-process-preview")
            .child(each(
                members,
                |&(id, _)| id,
                move |member, _| {
                    let item = computed(move || {
                        let (id, index) = member.get();
                        chat.messages.with(|messages| {
                            messages.get(index).filter(|m| message_id(m) == id).cloned()
                        })
                    });
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .py(px(3.))
                        .child(
                            view()
                                .flex_none()
                                .w(px(14.))
                                .h(px(14.))
                                .items_center()
                                .justify_center()
                                .child(
                                    view()
                                        .w(px(4.))
                                        .h(px(4.))
                                        .rounded_full()
                                        .bg(MUTED.opacity(0.6)),
                                ),
                        )
                        .child(
                            text(move || match item.get() {
                                Some(Message::Thinking {
                                    text,
                                    streaming,
                                    duration_ms,
                                    ..
                                }) => message_preview(&text).unwrap_or_else(|| {
                                    process_labels().thinking(streaming, duration_ms)
                                }),
                                Some(Message::Tool {
                                    name,
                                    summary,
                                    status,
                                    ..
                                }) => process_labels().tool(&name, &summary, status),
                                _ => String::new(),
                            })
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(MUTED),
                        )
                },
            )),
    )
}

fn group_members(chat: Chat, row: Memo<Option<TimelineRow>>) -> impl IntoElement {
    // Key the nested rows as well: a live group grows in place, and an older
    // history page can move every member to a different source index.
    let members = computed(move || {
        let Some(row) = row.get() else { return vec![] };
        let start = row.start;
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
    process::branch(each(
        members,
        |&(id, _)| id,
        move |member, _| {
            let item = computed(move || {
                let (id, index) = member.get();
                chat.messages
                    .with(|messages| messages.get(index).filter(|m| message_id(m) == id).cloned())
            });
            message_row(item, chat.expanded, chat.previews, chat)
        },
    ))
}

fn step_header(item: &Option<Message>) -> Header {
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
            let (streaming, duration) = match item {
                Some(Message::Thinking {
                    streaming,
                    duration_ms,
                    ..
                }) => (*streaming, *duration_ms),
                _ => (false, None),
            };
            let title = labels.thinking(streaming, duration);
            Header {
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
                can_toggle: true,
            }
        }
    }
}

fn step_row(
    row: Memo<Option<Message>>,
    expanded: Signal<Disclosures>,
    tool: bool,
) -> impl IntoElement {
    let header = computed(move || row.with(step_header));
    let id = computed(move || row.with(|m| m.as_ref().map(message_id)));
    let open = computed(move || {
        header.with(|h| h.can_toggle)
            && id
                .get()
                .is_some_and(|id| expanded.with(|s| s.steps.contains(&id)))
    });
    let content = if tool {
        dynamic(move || {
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
                .gap_2()
                .child(when(
                    move || output.with(|s| !s.trim().is_empty()),
                    move || {
                        text(move || output.get())
                            .font_family("monospace")
                            .text_size(px(13.))
                            .line_height(px(19.))
                            .selectable(true)
                            .text_color(move || {
                                if header.with(|h| h.indicator == Indicator::Failed) {
                                    RED
                                } else {
                                    INK
                                }
                            })
                    },
                ))
                .child(when(
                    move || action.with(|s| !s.trim().is_empty()),
                    move || {
                        text(move || action.get())
                            .font_family("monospace")
                            .text_xs()
                            .line_height(px(18.))
                            .selectable(true)
                            .text_color(MUTED)
                    },
                ))
        })
    } else {
        text(move || {
            row.with(|m| match m {
                Some(Message::Thinking { text, .. }) => text.clone(),
                _ => String::new(),
            })
        })
        .selectable(true)
        .text_size(px(13.))
        .line_height(px(19.))
        .text_color(MUTED)
        .into_element()
    };
    process::disclosure(
        if tool { "chat-tool" } else { "chat-thinking" },
        header,
        open,
        move || {
            if let Some(id) = id.get_untracked() {
                expanded.update(|s| {
                    if !s.steps.remove(&id) {
                        s.steps.insert(id);
                    }
                });
            }
        },
        process::details(content),
        None,
    )
}

fn message_row(
    row: Memo<Option<Message>>,
    expanded: Signal<Disclosures>,
    previews: Previews,
    chat: Chat,
) -> impl IntoElement {
    let kind = computed(move || row.with(|item| item.as_ref().map(MessageKind::of)));
    view()
        .w_full()
        .py(move || match kind.get() {
            Some(MessageKind::Thinking | MessageKind::Tool) => px(0.),
            _ => px(6.),
        })
        .child(dynamic(move || match kind.get() {
            Some(MessageKind::User) => view()
                .w_full()
                .flex_row()
                .justify_end()
                .child(
                    view()
                        .test_id("chat-user-bubble")
                        .px(px(15.))
                        .py(px(11.))
                        .rounded_t(px(20.))
                        .rounded_b(px(5.))
                        .bg(ACCENT_TINT)
                        .max_w(Percentage(0.82))
                        .child(dynamic(move || previews.bubble_styled(row.get(), false))),
                )
                .into_element(),
            Some(MessageKind::Assistant) => view()
                .w_full()
                .rounded(px(20.))
                .bg(PANEL)
                .border_1()
                .border_color(MUTED.opacity(0.12))
                .px(px(15.))
                .py(px(13.))
                .gap(px(6.))
                .child(
                    view()
                        .test_id("chat-assistant-agent")
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .child({
                            let src_memo = chat.agent_icon_source(
                                chat.current
                                    .with(|c| c.as_ref().and_then(|s| s.agent_id.clone())),
                                chat.current.with(|c| {
                                    c.as_ref().map(|s| s.agent.clone()).unwrap_or_default()
                                }),
                            );
                            view()
                                .size(px(26.))
                                .rounded(px(8.))
                                .bg(ACCENT_TINT)
                                .items_center()
                                .justify_center()
                                .accessibility_elements_hidden(true)
                                .child(dynamic(move || match src_memo.get() {
                                    Some(src) => svg(src).size(px(18.)).into_element(),
                                    None => icon(crate::ui::ICON_SPARK, 14., BLUE).into_element(),
                                }))
                        })
                        .child(
                            text(move || {
                                chat.current.with(|c| {
                                    c.as_ref()
                                        .map(|s| s.agent.clone())
                                        .filter(|a| !a.trim().is_empty())
                                        .unwrap_or_else(|| tr("Assistant", "智能体").to_owned())
                                })
                            })
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(INK),
                        ),
                )
                .child(
                    nsh_base::text_view()
                        .w_full()
                        .markdown(move || match row.get() {
                            Some(Message::Assistant { text, .. }) => Some(SharedString::from(text)),
                            _ => None,
                        })
                        .options(markdown_options())
                        .selectable(true)
                        .text_color(INK)
                        .text_size(px(15.))
                        .line_height(px(23.))
                        .code_block_actions(vec![TextViewCodeAction::new("copy")]),
                )
                .into_element(),
            Some(MessageKind::Thinking) => step_row(row, expanded, false).into_element(),
            Some(MessageKind::Tool) => step_row(row, expanded, true).into_element(),
            Some(MessageKind::Notice) => view()
                .w_full()
                .child(
                    text(move || match row.get() {
                        Some(Message::Notice { text, .. }) => text,
                        _ => String::new(),
                    })
                    .selectable(true)
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(move || match row.get() {
                        Some(Message::Notice { tone, .. }) => match tone {
                            NoticeTone::Info => MUTED,
                            NoticeTone::Warning => AMBER,
                            NoticeTone::Error => RED,
                        },
                        _ => MUTED,
                    }),
                )
                .into_element(),
            None => view().into_element(),
        }))
}

#[cfg(test)]
mod tests;
