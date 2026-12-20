//! Message timeline: virtualized list + rendering for each item kind.

use nsh_base::text_view::MarkdownOptions;
use nsh_base::theme;
use nsh_core::prelude::*;
use nsh_core::LiveRegion;

use crate::agent::reducer::{NoticeTone, ToolStatus, TurnSummary};
use crate::state::{ItemData, ItemSlot, SessionModel, Store};

pub fn messages(_store: Store, session: SessionModel) -> impl IntoElement {
    let items = session.items;
    list(
        move || items.with(Vec::len),
        move |at| {
            view()
                .w_full()
                .px(px(24.0))
                .py(px(6.0))
                .child(dynamic(move || {
                    let index = at.index();
                    match items.with_untracked(|list| list.get(index).copied()) {
                        Some(slot) => item_view(slot).into_element(),
                        None => view().into_element(),
                    }
                }))
        },
    )
    .estimated_item_size(px(56.0))
    .follow_end(px(120.0))
    .flex_1()
    .w_full()
    .px(px(16.0))
}

fn markdown_options() -> MarkdownOptions {
    let mut options = MarkdownOptions::default();
    options.streaming = true;
    options.math = false;
    options.html = false;
    options
}

fn item_view(slot: ItemSlot) -> impl IntoElement {
    // An item's kind never changes (each item owns one signal; only content/status is updated).
    let data = slot.data.get_untracked();
    match data {
        ItemData::User { .. } => user_view(slot).into_element(),
        ItemData::Assistant { .. } => assistant_view(slot).into_element(),
        ItemData::Thinking { .. } => thinking_view(slot).into_element(),
        ItemData::Tool(_) => tool_view(slot).into_element(),
        ItemData::Notice { .. } => notice_view(slot).into_element(),
        ItemData::TurnResult(_) => turn_result_view(slot).into_element(),
    }
}

fn user_view(slot: ItemSlot) -> impl IntoElement {
    let data = slot.data;
    view()
        .w_full()
        .flex_row()
        .justify_end()
        .py(px(4.0))
        .child(
            view()
                .max_w(px(620.0))
                .px(px(14.0))
                .py(px(9.0))
                .rounded(px(14.0))
                .bg(move || theme().secondary)
                .flex_col()
                .gap(px(6.0))
                .child(when(
                    move || match data.get() {
                        ItemData::User { attachments, .. } => !attachments.is_empty(),
                        _ => false,
                    },
                    move || {
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.0))
                            .child(each(
                                move || match data.get() {
                                    ItemData::User { attachments, .. } => attachments,
                                    _ => Vec::new(),
                                },
                                |attachment: &crate::agent::events::MessageAttachment| {
                                    format!(
                                        "{}:{}:{}",
                                        attachment.name, attachment.size, attachment.mime
                                    )
                                },
                                move |attachment, _| {
                                    user_attachment_view(attachment.get())
                                },
                            ))
                    },
                ))
                .child(
                    text(move || match data.get() {
                        ItemData::User { text, .. } => text,
                        _ => String::new(),
                    })
                    .text_size(px(14.0))
                    .text_color(move || theme().secondary_foreground)
                    .select_text(),
                ),
        )
}

fn user_attachment_view(attachment: crate::agent::events::MessageAttachment) -> impl IntoElement {
    use crate::agent::events::AttachmentKind;
    if attachment.kind == AttachmentKind::Image {
        if let Some(preview) = attachment.preview.clone() {
            return view()
                .w(px(52.0))
                .h(px(52.0))
                .rounded(px(8.0))
                .overflow_hidden()
                .child(
                    image(preview)
                        .w(px(52.0))
                        .h(px(52.0))
                        .accessible(true)
                        .label(attachment.name.clone()),
                )
                .into_element();
        }
    }
    let label = format!(
        "{} · {}",
        attachment.name,
        crate::state::composer::format_size(attachment.size)
    );
    view()
        .px(px(8.0))
        .py(px(4.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().background)
        .child(
            text(label)
                .text_size(px(11.0))
                .text_color(move || theme().secondary_foreground)
                .truncate(),
        )
        .into_element()
}

fn assistant_view(slot: ItemSlot) -> impl IntoElement {
    let data = slot.data;
    view()
        .w_full()
        .py(px(2.0))
        .items_start()
        .child(
            nsh_base::text_view()
                .w_full()
                .markdown(move || {
                    Some(SharedString::from(data.with(|item| match item {
                        ItemData::Assistant { text, .. } => text.clone(),
                        _ => String::new(),
                    })))
                })
                .options(markdown_options())
                .selectable(true),
        )
}

/// One dot of the three-dot thinking wave: fades down and back up on a
/// loop, each dot a beat after the previous one.
fn thinking_dot_spec(index: usize) -> MotionSpec {
    MotionSpec::new(
        KeyframeTiming::new(1100.0)
            .easing(Easing::EaseInOut)
            .delay(index as f32 * 160.0)
            .infinite(),
    )
    .values(MotionChannel::Opacity, [0.25, 1.0, 0.25])
}

/// A short fade for the thought text when the block is expanded.
fn thinking_body_spec() -> MotionSpec {
    MotionSpec::new(KeyframeTiming::new(180.0).easing(Easing::EaseOut))
        .values(MotionChannel::Opacity, [0.0, 1.0])
}

fn thinking_view(slot: ItemSlot) -> impl IntoElement {
    let data = slot.data;
    let open = slot.open;
    let streaming = computed(move || {
        matches!(
            data.get(),
            ItemData::Thinking {
                streaming: true,
                ..
            }
        )
    });
    // Decorative dots and the expand fade; native animation values, so they
    // run on the UI thread without rebuilding this row. `play` honors the
    // system's reduce-motion setting.
    let dots = [motion(), motion(), motion()];
    let body = motion();
    effect(move || {
        if streaming.get() {
            for (index, dot) in dots.iter().enumerate() {
                dot.entering(thinking_dot_spec(index));
            }
        } else {
            for dot in &dots {
                dot.reset();
            }
        }
    });
    view()
        .w_full()
        .py(px(2.0))
        .flex_col()
        .child(
            view()
                .accessible(true)
                .role(AccessibilityRole::Button)
                .label(move || match data.get() {
                    ItemData::Thinking { streaming, .. } if streaming => "Thinking…".to_owned(),
                    _ => "Thought process".to_owned(),
                })
                .accessibility_state(move || AccessibilityState {
                    expanded: Some(open.get()),
                    ..AccessibilityState::default()
                })
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .py(px(2.0))
                .cursor_pointer()
                .active(|s| s.opacity(0.6))
                .on_press(move || open.update(|v| *v = !*v))
                .child(
                    text(move || if open.get() { "▾" } else { "▸" })
                        .text_size(px(11.0))
                        .text_color(move || theme().muted_foreground),
                )
                .child(
                    text(move || {
                        if streaming.get() {
                            "Thinking"
                        } else {
                            "Thought process"
                        }
                    })
                    .text_size(px(12.0))
                    .text_color(move || theme().muted_foreground),
                )
                .child(when(
                    move || streaming.get(),
                    move || {
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(3.0))
                            .children(dots.iter().map(|dot| {
                                view()
                                    .w(px(4.0))
                                    .h(px(4.0))
                                    .rounded(px(2.0))
                                    .bg(move || theme().primary)
                                    .bind_motion(dot)
                            }))
                    },
                )),
        )
        .child(when(
            move || open.get(),
            move || {
                body.entering(thinking_body_spec());
                view()
                    .pl(px(16.0))
                    .pb(px(4.0))
                    .bind_motion(&body)
                    .child(
                        text(move || match data.get() {
                            ItemData::Thinking { text, .. } => text,
                            _ => String::new(),
                        })
                        .text_size(px(12.0))
                        .text_color(move || theme().muted_foreground)
                        .select_text(),
                    )
            },
        ))
}

fn tool_view(slot: ItemSlot) -> impl IntoElement {
    let data = slot.data;
    let open = slot.open;
    view()
        .w_full()
        .py(px(3.0))
        .child(
            view()
                .w_full()
                .rounded(px(10.0))
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().card)
                .overflow_hidden()
                .child(
                    view()
                        .accessible(true)
                        .role(AccessibilityRole::Button)
                        .label(move || match data.get() {
                            ItemData::Tool(tool) => format!(
                                "Tool {} — {} ({})",
                                tool.name,
                                tool_summary(&tool),
                                tool_status_label(tool.status)
                            ),
                            _ => String::new(),
                        })
                        .accessibility_state(move || AccessibilityState {
                            expanded: Some(open.get()),
                            ..AccessibilityState::default()
                        })
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .px(px(12.0))
                        .py(px(8.0))
                        .cursor_pointer()
                        .active(|s| s.opacity(0.7))
                        .on_press(move || open.update(|v| *v = !*v))
                        .child(
                            text(move || if open.get() { "▾" } else { "▸" })
                                .text_size(px(11.0))
                                .text_color(move || theme().muted_foreground),
                        )
                        .child(
                            text(move || match data.get() {
                                ItemData::Tool(tool) => tool.name,
                                _ => String::new(),
                            })
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().card_foreground),
                        )
                        .child(
                            text(move || match data.get() {
                                ItemData::Tool(tool) => tool_summary(&tool),
                                _ => String::new(),
                            })
                            .flex_1()
                            .text_size(px(12.0))
                            .text_color(move || theme().muted_foreground)
                            .truncate(),
                        )
                        .child(
                            text(move || match data.get() {
                                ItemData::Tool(tool) => tool_status_label(tool.status).to_owned(),
                                _ => String::new(),
                            })
                            .text_size(px(12.0))
                            .text_color(move || match data.get() {
                                ItemData::Tool(tool) => tool_status_color(tool.status),
                                _ => theme().muted_foreground,
                            }),
                        ),
                )
                .child(when(
                    move || open.get(),
                    move || {
                        view()
                            .w_full()
                            .px(px(12.0))
                            .pb(px(10.0))
                            .gap(px(6.0))
                            .child(
                                text(move || match data.get() {
                                    ItemData::Tool(tool) => {
                                        tool_input_detail(&tool.name, &tool.input)
                                    }
                                    _ => String::new(),
                                })
                                .text_size(px(12.0))
                                .text_color(move || theme().muted_foreground)
                                .select_text(),
                            )
                            .child(when(
                                move || match data.get() {
                                    ItemData::Tool(tool) => tool.result.is_some(),
                                    _ => false,
                                },
                                move || {
                                    view().w_full().child(
                                        text(move || match data.get() {
                                            ItemData::Tool(tool) => tool
                                                .result
                                                .as_deref()
                                                .map(|r| clip_text(r, 4000))
                                                .unwrap_or_default(),
                                            _ => String::new(),
                                        })
                                        .text_size(px(12.0))
                                        .text_color(move || match data.get() {
                                            ItemData::Tool(tool) if tool.is_error => {
                                                theme().destructive
                                            }
                                            _ => theme().foreground,
                                        })
                                        .select_text(),
                                    )
                                },
                            ))
                    },
                )),
        )
}

fn notice_view(slot: ItemSlot) -> impl IntoElement {
    let data = slot.data;
    view().w_full().py(px(4.0)).child(
        text(move || match data.get() {
            ItemData::Notice { text, .. } => text,
            _ => String::new(),
        })
        .role(move || match data.get() {
            ItemData::Notice { tone: NoticeTone::Error, .. } => AccessibilityRole::Alert,
            _ => AccessibilityRole::Status,
        })
        .accessibility_live_region(move || match data.get() {
            ItemData::Notice { tone: NoticeTone::Error, .. } => LiveRegion::Assertive,
            _ => LiveRegion::Polite,
        })
        .text_size(px(12.0))
        .text_color(move || match data.get() {
            ItemData::Notice { tone, .. } => match tone {
                NoticeTone::Info => theme().muted_foreground,
                NoticeTone::Warning => theme().muted_foreground,
                NoticeTone::Error => theme().destructive,
            },
            _ => theme().muted_foreground,
        }),
    )
}

fn turn_result_view(slot: ItemSlot) -> impl IntoElement {
    let data = slot.data;
    view().w_full().py(px(6.0)).flex_col().gap(px(2.0)).child(
        text(move || match data.get() {
            ItemData::TurnResult(summary) => turn_summary_line(&summary),
            _ => String::new(),
        })
        .text_size(px(12.0))
        .text_color(move || match data.get() {
            ItemData::TurnResult(summary) if summary.is_error => theme().destructive,
            _ => theme().muted_foreground,
        }),
    )
}

fn turn_summary_line(summary: &TurnSummary) -> String {
    if let Some(note) = &summary.note {
        return note.clone();
    }
    let mut parts: Vec<String> = Vec::new();
    if let Some(duration) = summary.duration_ms {
        parts.push(format!("{:.1}s", duration as f64 / 1000.0));
    }
    if let Some(turns) = summary.num_turns {
        parts.push(if turns == 1 { "1 turn".to_owned() } else { format!("{turns} turns") });
    }
    if let Some(cost) = summary.cost_usd {
        parts.push(format!("${cost:.3}"));
    }
    if parts.is_empty() {
        String::new()
    } else {
        parts.join(" · ")
    }
}

fn tool_summary(tool: &crate::agent::reducer::ToolItem) -> String {
    crate::state::tool_input_summary(&tool.name, &tool.input)
}

fn tool_input_detail(name: &str, input: &serde_json::Value) -> String {
    let pretty = serde_json::to_string_pretty(input).unwrap_or_default();
    clip_text(&format!("{name} input:\n{pretty}"), 4000)
}

fn clip_text(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        let mut clipped: String = text.chars().take(max).collect();
        clipped.push_str("\n… (truncated)");
        clipped
    }
}

fn tool_status_label(status: ToolStatus) -> &'static str {
    match status {
        ToolStatus::Running => "Running",
        ToolStatus::AwaitingPermission => "Awaiting approval",
        ToolStatus::Denied => "Denied",
        ToolStatus::Done => "Done",
        ToolStatus::Failed => "Failed",
    }
}

fn tool_status_color(status: ToolStatus) -> AdaptiveColor {
    match status {
        ToolStatus::Running => theme().primary,
        ToolStatus::AwaitingPermission => theme().destructive,
        ToolStatus::Denied => theme().muted_foreground,
        ToolStatus::Done => theme().muted_foreground,
        ToolStatus::Failed => theme().destructive,
    }
}
