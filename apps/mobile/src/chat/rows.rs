use super::*;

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

fn markdown_options() -> MarkdownOptions {
    let mut options = MarkdownOptions::default();
    options.math = false;
    options.html = false;
    options
}

fn tool_status_color(status: ToolStatus) -> AdaptiveColor {
    match status {
        ToolStatus::Running => BLUE,
        ToolStatus::AwaitingPermission => AMBER,
        ToolStatus::Denied | ToolStatus::Failed => RED,
        ToolStatus::Done => GREEN,
        ToolStatus::Interrupted => MUTED,
    }
}

pub(super) fn message_row(
    row: Memo<Option<Message>>,
    expanded: Signal<HashSet<u64>>,
) -> impl IntoElement {
    let kind = computed(move || row.with(|item| item.as_ref().map(MessageKind::of)));
    view()
        .w_full()
        .px(px(16.))
        .py(px(6.))
        .child(dynamic(move || match kind.get() {
            Some(MessageKind::User) => view()
                .w_full()
                .flex_row()
                .justify_end()
                .child(
                    text(move || match row.get() {
                        Some(Message::User { text, .. }) => text,
                        _ => String::new(),
                    })
                    .selectable(true)
                    .text_size(px(16.))
                    .line_height(px(23.))
                    .text_color(INK)
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(20.))
                    .bg(BLUE.opacity(0.10))
                    .max_w(Percentage(0.82)),
                )
                .into_element(),
            Some(MessageKind::Assistant) => view()
                .w_full()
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
                        .text_size(px(16.))
                        .line_height(px(24.))
                        .code_block_actions(vec![TextViewCodeAction::new("copy")]),
                )
                .into_element(),
            Some(MessageKind::Thinking) => {
                let open = computed(move || {
                    row.with(|item| match item {
                        Some(Message::Thinking { id, .. }) => expanded.with(|ids| ids.contains(id)),
                        _ => false,
                    })
                });
                view()
                    .w_full()
                    .pl(px(2.))
                    .child(
                        collapsible()
                            .open(move || open.get())
                            .reveal(true)
                            .content(
                                view()
                                    .w_full()
                                    .pt(px(4.))
                                    .pl(px(10.))
                                    .border_l_1()
                                    .border_color(MUTED.opacity(0.35))
                                    .child(
                                        text(move || match row.get() {
                                            Some(Message::Thinking { text, .. }) => text,
                                            _ => String::new(),
                                        })
                                        .selectable(true)
                                        .text_size(px(13.))
                                        .line_height(px(19.))
                                        .text_color(MUTED),
                                    ),
                            )
                            .child(
                                button()
                                    .test_id("chat-thinking")
                                    .w_full()
                                    .h(px(40.))
                                    .rounded(px(8.))
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.))
                                    .expanded(move || Some(open.get()))
                                    .accessibility_label(move || {
                                        Some(SharedString::from(match row.get() {
                                            Some(Message::Thinking {
                                                streaming,
                                                duration_ms,
                                                ..
                                            }) => thinking_label(streaming, duration_ms),
                                            _ => String::new(),
                                        }))
                                    })
                                    .active(|s| s.opacity(0.6))
                                    .on_press(move || {
                                        let Some(id) = row.with_untracked(|item| match item {
                                            Some(Message::Thinking { id, .. }) => Some(*id),
                                            _ => None,
                                        }) else {
                                            return;
                                        };
                                        expanded.update(|ids| {
                                            if !ids.remove(&id) {
                                                ids.insert(id);
                                            }
                                        });
                                    })
                                    .child(
                                        text(move || match row.get() {
                                            Some(Message::Thinking {
                                                streaming,
                                                duration_ms,
                                                ..
                                            }) => thinking_label(streaming, duration_ms),
                                            _ => String::new(),
                                        })
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(MUTED),
                                    )
                                    .child(dynamic(move || {
                                        icon(
                                            if open.get() {
                                                ICON_CHEVRON_DOWN
                                            } else {
                                                ICON_CHEVRON_RIGHT
                                            },
                                            14.0,
                                            MUTED,
                                        )
                                        .into_element()
                                    })),
                            ),
                    )
                    .into_element()
            }
            Some(MessageKind::Tool) => {
                let open = computed(move || {
                    row.with(|item| match item {
                        Some(Message::Tool { id, .. }) => expanded.with(|ids| ids.contains(id)),
                        _ => false,
                    })
                });
                let has_output = computed(move || {
                    row.with(|item| match item {
                        Some(Message::Tool {
                            output: Some(output),
                            ..
                        }) => !output.trim().is_empty(),
                        _ => false,
                    })
                });
                view()
                    .w_full()
                    .rounded(px(14.))
                    .bg(MUTED.opacity(0.06))
                    .border_1()
                    .border_color(MUTED.opacity(0.12))
                    .px(px(12.))
                    .py(px(5.))
                    .child(
                        collapsible()
                            .open(move || open.get())
                            .reveal(true)
                            .content(
                                view()
                                    .w_full()
                                    .pb(px(4.))
                                    .pl(px(10.))
                                    .border_l_1()
                                    .border_color(MUTED.opacity(0.35))
                                    .child(
                                        text(move || match row.get() {
                                            Some(Message::Tool { output, .. }) => {
                                                output.unwrap_or_default()
                                            }
                                            _ => String::new(),
                                        })
                                        .selectable(true)
                                        .font_family("monospace")
                                        .text_size(px(12.))
                                        .line_height(px(18.))
                                        .text_color(MUTED),
                                    ),
                            )
                            .child(
                                button()
                                    .test_id("chat-tool")
                                    .w_full()
                                    .min_h(px(36.))
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(10.))
                                    .expanded(move || Some(open.get()))
                                    .active(|s| s.opacity(0.6))
                                    .on_press(move || {
                                        if !has_output.with_untracked(|has| *has) {
                                            return;
                                        }
                                        let Some(id) = row.with_untracked(|item| match item {
                                            Some(Message::Tool { id, .. }) => Some(*id),
                                            _ => None,
                                        }) else {
                                            return;
                                        };
                                        expanded.update(|ids| {
                                            if !ids.remove(&id) {
                                                ids.insert(id);
                                            }
                                        });
                                    })
                                    .child(
                                        text(move || match row.get() {
                                            Some(Message::Tool { name, summary, .. }) => {
                                                if summary.is_empty() {
                                                    name
                                                } else {
                                                    format!("{name} · {summary}")
                                                }
                                            }
                                            _ => String::new(),
                                        })
                                        .flex_1()
                                        .truncate()
                                        .font_family("monospace")
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_size(px(12.))
                                        .text_color(INK),
                                    )
                                    .child(
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(6.))
                                            .child(
                                                text(move || match row.get() {
                                                    Some(Message::Tool { status, .. }) => {
                                                        tool_status_label(status)
                                                    }
                                                    _ => "",
                                                })
                                                .text_size(px(12.))
                                                .text_color(move || match row.get() {
                                                    Some(Message::Tool { status, .. }) => {
                                                        tool_status_color(status)
                                                    }
                                                    _ => MUTED,
                                                }),
                                            )
                                            .child(when(
                                                move || has_output.get(),
                                                move || {
                                                    dynamic(move || {
                                                        icon(
                                                            if open.get() {
                                                                ICON_CHEVRON_DOWN
                                                            } else {
                                                                ICON_CHEVRON_RIGHT
                                                            },
                                                            14.0,
                                                            MUTED,
                                                        )
                                                        .into_element()
                                                    })
                                                },
                                            )),
                                    ),
                            ),
                    )
                    .into_element()
            }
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
mod tests {
    use super::*;
    use nsh_engine::EngineConfig;
    use nsh_testing::Headless;

    #[component]
    fn ThinkingFixture() -> impl IntoElement {
        let messages = signal(vec![Message::Thinking {
            id: 7,
            text: "hidden thought".into(),
            streaming: false,
            duration_ms: Some(1200),
        }]);
        let open = signal(HashSet::new());
        let row = computed(move || messages.with(|rows| rows.first().cloned()));
        view().child(message_row(row, open))
    }

    #[component]
    fn ToolFixture() -> impl IntoElement {
        let messages = signal(vec![Message::Tool {
            id: 11,
            name: "bash".into(),
            summary: "ls".into(),
            status: ToolStatus::Done,
            output: Some("hidden output".into()),
        }]);
        let expanded = signal(HashSet::new());
        let row = computed(move || messages.with(|rows| rows.first().cloned()));
        view().child(message_row(row, expanded))
    }

    #[test]
    fn tool_row_is_collapsed_until_pressed() {
        let mut app = Headless::start(EngineConfig::new(
            nsh_testing::windowed_root::<ToolFixture>(),
        ))
        .unwrap();
        app.wait_for("bash · ls").unwrap();
        assert!(!app
            .screen()
            .texts()
            .iter()
            .any(|text| text.contains("hidden output")));
        app.press("id:chat-tool").unwrap();
        app.wait_for("hidden output").unwrap();
        app.press("id:chat-tool").unwrap();
        app.wait_for_gone("hidden output", Duration::from_secs(2))
            .unwrap();
    }

    #[test]
    fn thinking_row_is_collapsed_until_pressed() {
        let mut app = Headless::start(EngineConfig::new(nsh_testing::windowed_root::<
            ThinkingFixture,
        >()))
        .unwrap();
        app.wait_for("Thought for 1s").unwrap();
        assert!(!app
            .screen()
            .texts()
            .iter()
            .any(|text| text.contains("hidden thought")));
        app.press("id:chat-thinking").unwrap();
        app.wait_for("hidden thought").unwrap();
        app.press("id:chat-thinking").unwrap();
        app.wait_for_gone("hidden thought", Duration::from_secs(2))
            .unwrap();
    }
}
