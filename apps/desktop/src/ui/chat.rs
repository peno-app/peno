//! Message timeline: virtualized list + rendering for each item kind.

use std::time::Duration;

use nsh_base::text_view::{
    Block, CodeBlock, Document, MarkdownOptions, TextViewClasses, TextViewCodeAction, TextViewLinks,
};
use nsh_base::theme;
use nsh_base::{button, collapsible};
use nsh_core::prelude::*;
use nsh_core::LiveRegion;

use crate::agent::reducer::{NoticeTone, ToolStatus, TurnSummary};
use crate::i18n::tr;
use crate::ui::format_speed;
use crate::state::{ItemData, ItemSlot, SessionModel, Store};

pub fn messages(_store: Store, session: SessionModel) -> impl IntoElement {
    let items = session.items;
    let scroll_ref = element_ref();
    let at_end = signal(true);
    const FOLLOW_THRESHOLD: f32 = 120.0;
    view()
        .flex_1()
        .w_full()
        .relative()
        .flex_col()
        .child(
            list(
                move || items.with(Vec::len),
                move |at| {
                    view()
                        .w_full()
                        .px(px(28.0))
                        .child(dynamic(move || {
                            let index = at.index();
                            match items.with_untracked(|list| list.get(index).copied()) {
                                Some(slot) => {
                                    // Tool rows form a tight stack; prose keeps more air.
                                    let padding = match slot.data.get_untracked() {
                                        ItemData::Tool(_) => px(2.0),
                                        _ => px(8.0),
                                    };
                                    view()
                                        .w_full()
                                        .py(padding)
                                        .child(item_view(slot))
                                        .into_element()
                                }
                                None => view().into_element(),
                            }
                        }))
                },
            )
            .estimated_item_size(px(56.0))
            .follow_end(px(FOLLOW_THRESHOLD))
            .follow_end_animated(true)
            .element_ref(&scroll_ref)
            .on_scroll(move |event: &ScrollEvent| {
                let distance =
                    event.content_size.height.0 - (event.offset.y.0 + event.size.height.0);
                let next = distance <= FOLLOW_THRESHOLD;
                if at_end.get_untracked() != next {
                    at_end.set(next);
                }
            })
            .empty(
                view().w_full().pt(px(96.0)).flex_col().items_center().child(
                    text(move || {
                        tr(
                            "Send a message below to start the conversation.",
                            "在下方发送消息以开始对话。",
                        )
                    })
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground),
                ),
            )
            .flex_1()
            .w_full()
            .px(px(16.0)),
        )
        .child(when(
            move || !at_end.get(),
            move || {
                view()
                    .absolute()
                    .bottom(px(10.0))
                    .left(px(0.0))
                    .right(px(0.0))
                    .flex_row()
                    .justify_center()
                    .pointer_events(PointerEvents::BoxNone)
                    .child(
                        button()
                            .accessibility_label(move || {
                                Some(SharedString::from(tr(
                                    "Jump to latest message",
                                    "跳到最新消息",
                                )))
                            })
                            .flex_row()
                            .items_center()
                            .gap(px(5.0))
                            .px(px(12.0))
                            .py(px(6.0))
                            .rounded(px(16.0))
                            .border_1()
                            .border_color(move || theme().border)
                            .bg(move || theme().card)
                            .shadow_sm()
                            .cursor_pointer()
                            .active(|s| s.opacity(0.7))
                            .on_press(move || scroll_ref.scroll_to_end(true))
                            .child(
                                text("↓")
                                    .text_size(px(12.0))
                                    .text_color(move || theme().primary),
                            )
                            .child(
                                text(move || tr("Jump to latest", "跳到最新"))
                                    .text_size(px(12.0))
                                    .text_color(move || theme().card_foreground),
                            ),
                    )
            },
        ))
}

fn markdown_options(streaming: bool) -> MarkdownOptions {
    let mut options = MarkdownOptions::default();
    options.streaming = streaming;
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

/// A small caret pulsing at the end of a streaming reply.
fn streaming_caret_spec() -> MotionSpec {
    MotionSpec::new(
        KeyframeTiming::new(1000.0)
            .easing(Easing::EaseInOut)
            .infinite(),
    )
    .values(MotionChannel::Opacity, [1.0, 0.25, 1.0])
}

/// A completed code block: a header with its language and a copy button
/// over the syntax-highlighted body (the body reuses `TextView`'s built-in
/// highlighter with its own frame removed).
fn code_block_view(code: CodeBlock) -> impl IntoElement {
    let language = code
        .language
        .clone()
        .filter(|language| !language.trim().is_empty());
    let language_fallback = language.clone();
    let code_text = code.code.clone();
    let block = CodeBlock::new(language.clone(), code.code);
    let body = nsh_base::text_view()
        .w_full()
        .document(Document::new(vec![Block::CodeBlock(block)]))
        .options({
            let mut options = MarkdownOptions::default();
            options.math = false;
            options.html = false;
            options
        })
        .selectable(true)
        .classes(TextViewClasses {
            code_block: Some(SharedString::from(
                "border-0 rounded-none bg-transparent",
            )),
            code_block_scroll: Some(SharedString::from("bg-transparent")),
            ..TextViewClasses::default()
        });
    view()
        .w_full()
        .flex_col()
        .rounded(px(10.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().muted)
        .overflow_hidden()
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .pl(px(12.0))
                .pr(px(6.0))
                .py(px(4.0))
                .bg(move || theme().card)
                .border_b_1()
                .border_b_color(move || theme().border)
                .child(
                    text(move || {
                        language_fallback
                            .clone()
                            .unwrap_or_else(|| tr("Code", "代码"))
                    })
                    .text_size(px(11.0))
                    .font_weight(FontWeight::MEDIUM)
                    .font_family("monospace")
                    .text_color(move || theme().muted_foreground),
                )
                .child(copy_action("Copy code", "复制代码", move || code_text.clone())),
        )
        .child(body)
}

fn assistant_text(data: Signal<ItemData>, streaming: bool, caret: Motion) -> impl IntoElement {
    let base = nsh_base::text_view()
        .w_full()
        .markdown(move || {
            Some(SharedString::from(data.with(|item| match item {
                ItemData::Assistant { text, .. } => text.clone(),
                _ => String::new(),
            })))
        })
        .options(markdown_options(streaming))
        .selectable(true)
        .links(TextViewLinks::Open);
    if streaming {
        // While streaming, use the built-in incremental code blocks (and
        // attach the caret only while the reply streams).
        base.code_block_actions(vec![TextViewCodeAction::new("copy")])
            .streaming_caret(
                view()
                    .h(px(16.0))
                    .w(px(2.0))
                    .rounded(px(1.0))
                    .bg(move || theme().primary)
                    .bind_motion(&caret),
            )
    } else {
        base.render_code_block(|code| code_block_view(code.clone()))
    }
}

fn assistant_view(slot: ItemSlot) -> impl IntoElement {
    let data = slot.data;
    let streaming = computed(move || {
        matches!(
            data.get(),
            ItemData::Assistant {
                streaming: true,
                ..
            }
        )
    });
    let caret = motion();
    effect(move || {
        if streaming.get() && !reduce_motion() {
            caret.entering(streaming_caret_spec());
        } else {
            caret.reset();
        }
    });
    view()
        .group()
        .w_full()
        .py(px(2.0))
        .flex_col()
        .items_start()
        .child(
            when(
                move || streaming.get(),
                move || assistant_text(data, true, caret),
            )
            .otherwise(move || assistant_text(data, false, caret)),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .mt(px(2.0))
                .opacity(0.0)
                .group_hover(|s| s.opacity(1.0))
                .group_focus_within(|s| s.opacity(1.0))
                .transition_opacity()
                .duration(150.0)
                .child(copy_action("Copy reply", "复制回复", move || {
                    data.with(|item| match item {
                        ItemData::Assistant { text, .. } => text.clone(),
                        _ => String::new(),
                    })
                })),
        )
}

/// A small hover/ghost button that copies `text` and confirms with
/// "Copied" for a moment.
fn copy_action(
    label_en: &'static str,
    label_zh: &'static str,
    content: impl Fn() -> String + 'static,
) -> impl IntoElement {
    let copied = signal(false);
    let generation = signal(0u32);
    button()
        .accessibility_label(move || {
            Some(SharedString::from(if copied.get() {
                format!(
                    "{} — {}",
                    tr(label_en, label_zh),
                    tr("copied", "已复制")
                )
            } else {
                tr(label_en, label_zh)
            }))
        })
        .px(px(6.0))
        .py(px(2.0))
        .rounded(px(5.0))
        .cursor_pointer()
        .hover(|s| s.bg(move || theme().muted))
        .active(|s| s.opacity(0.6))
        .transition_colors()
        .on_press(move || {
            let value = content();
            if value.is_empty() {
                return;
            }
            let _ = set_clipboard_text(value);
            copied.set(true);
            let next = generation.get_untracked().wrapping_add(1);
            generation.set(next);
            let _ = set_timeout(Duration::from_millis(1400), move || {
                if generation.get_untracked() == next {
                    copied.set(false);
                }
            });
        })
        .child(
            text(move || {
                if copied.get() {
                    tr("Copied", "已复制")
                } else {
                    tr("Copy", "复制")
                }
            })
                .text_size(px(11.0))
                .text_color(move || {
                    if copied.get() {
                        theme().primary
                    } else {
                        theme().muted_foreground
                    }
                }),
        )
}

/// A chevron that turns down when `open` and returns when closed.
fn disclosure_chevron(open: Signal<bool>) -> impl IntoElement {
    let angle = animated_value(0.0);
    effect(move || {
        let target = if open.get() { 90.0 } else { 0.0 };
        if reduce_motion() {
            angle.set(target);
        } else {
            let _ = angle.timing(target, 140.0, Easing::EaseOut);
        }
    });
    text("▸")
        .text_size(px(11.0))
        .text_color(move || theme().muted_foreground)
        .bind_rotate(&angle)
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
    // Decorative dots; native animation values, so they run on the UI
    // thread without rebuilding this row. `play` honors the system's
    // reduce-motion setting.
    let dots = [motion(), motion(), motion()];
    effect(move || {
        if streaming.get() && !reduce_motion() {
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
            collapsible()
                .open(open)
                .reveal(true)
                .content(
                    view().pl(px(16.0)).pb(px(4.0)).child(
                        text(move || match data.get() {
                            ItemData::Thinking { text, .. } => text,
                            _ => String::new(),
                        })
                        .text_size(px(12.0))
                        .text_color(move || theme().muted_foreground)
                        .select_text(),
                    ),
                )
                .child(
                    button()
                        .expanded(move || Some(open.get()))
                        .accessibility_label(move || {
                            Some(SharedString::from(match data.get() {
                                ItemData::Thinking { streaming, .. } if streaming => {
                                    tr("Thinking…", "正在思考…")
                                }
                                _ => tr("Thought process", "思考过程"),
                            }))
                        })
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .py(px(2.0))
                        .cursor_pointer()
                        .active(|s| s.opacity(0.6))
                        .on_press(move || open.update(|v| *v = !*v))
                        .child(disclosure_chevron(open))
                        .child(
                            text(move || {
                                if streaming.get() {
                                    tr("Thinking", "正在思考")
                                } else {
                                    tr("Thought process", "思考过程")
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
                ),
        )
}

fn tool_status_glyph(status: ToolStatus) -> &'static str {
    match status {
        ToolStatus::Running => "◐",
        ToolStatus::AwaitingPermission => "!",
        ToolStatus::Denied => "⊘",
        ToolStatus::Done => "✓",
        ToolStatus::Failed => "✕",
    }
}

fn tool_glyph_color(status: ToolStatus) -> AdaptiveColor {
    match status {
        ToolStatus::Running => theme().primary,
        ToolStatus::AwaitingPermission => theme().destructive,
        ToolStatus::Denied => theme().muted_foreground,
        ToolStatus::Done => theme().primary,
        ToolStatus::Failed => theme().destructive,
    }
}

fn tool_view(slot: ItemSlot) -> impl IntoElement {
    let data = slot.data;
    let open = slot.open;
    let running = computed(move || {
        matches!(
            data.get(),
            ItemData::Tool(tool) if tool.status == ToolStatus::Running
        )
    });
    let spin = motion();
    effect(move || {
        if running.get() {
            spin.play(MotionPreset::Spin);
        } else {
            spin.reset();
        }
    });
    view()
        .w_full()
        .py(px(1.0))
        .child(
            view()
                .w_full()
                .rounded(px(8.0))
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().card)
                .overflow_hidden()
                .child(
                    collapsible()
                        .open(open)
                        .reveal(true)
                        .content(
                            view()
                                .w_full()
                                .px(px(10.0))
                                .pb(px(8.0))
                                .flex_col()
                                .gap(px(5.0))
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
                                        view()
                                            .w_full()
                                            .flex_col()
                                            .gap(px(4.0))
                                            .child(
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
                                            .child(
                                                view().w_full().flex_row().justify_end().child(
                                                    copy_action("Copy tool output", "复制工具输出", move || {
                                                        data.with(|item| match item {
                                                            ItemData::Tool(tool) => tool
                                                                .result
                                                                .clone()
                                                                .unwrap_or_default(),
                                                            _ => String::new(),
                                                        })
                                                    }),
                                                ),
                                            )
                                    },
                                )),
                        )
                        .child(
                            button()
                                .expanded(move || Some(open.get()))
                                .accessibility_label(move || {
                                    Some(SharedString::from(match data.get() {
                                        ItemData::Tool(tool) => format!(
                                            "{} {} — {} ({})",
                                            tr("Tool", "工具"),
                                            tool.name,
                                            tool_summary(&tool),
                                            tool_status_label(tool.status)
                                        ),
                                        _ => String::new(),
                                    }))
                                })
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .px(px(10.0))
                                .py(px(5.0))
                                .cursor_pointer()
                                .active(|s| s.opacity(0.7))
                                .on_press(move || open.update(|v| *v = !*v))
                                .child(disclosure_chevron(open))
                                .child(
                                    text(move || match data.get() {
                                        ItemData::Tool(tool) => tool.name,
                                        _ => String::new(),
                                    })
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || theme().card_foreground),
                                )
                                .child(
                                    text(move || match data.get() {
                                        ItemData::Tool(tool) => tool_summary(&tool),
                                        _ => String::new(),
                                    })
                                    .flex_1()
                                    .text_size(px(11.5))
                                    .text_color(move || theme().muted_foreground)
                                    .truncate(),
                                )
                                .child(
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(
                                            view().bind_motion(&spin).child(
                                                text(move || match data.get() {
                                                    ItemData::Tool(tool) => {
                                                        tool_status_glyph(tool.status).to_owned()
                                                    }
                                                    _ => String::new(),
                                                })
                                                .text_size(px(11.5))
                                                .text_color(move || match data.get() {
                                                    ItemData::Tool(tool) => {
                                                        tool_glyph_color(tool.status)
                                                    }
                                                    _ => theme().muted_foreground,
                                                }),
                                            ),
                                        )
                                        .child(
                                            text(move || match data.get() {
                                                ItemData::Tool(tool) => {
                                                    tool_status_label(tool.status).to_owned()
                                                }
                                                _ => String::new(),
                                            })
                                            .text_size(px(11.5))
                                            .text_color(move || match data.get() {
                                                ItemData::Tool(tool) => {
                                                    tool_status_color(tool.status)
                                                }
                                                _ => theme().muted_foreground,
                                            }),
                                        ),
                                ),
                        ),
                ),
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
        parts.push(if turns == 1 {
            tr("1 turn", "1 轮")
        } else {
            format!("{turns} {}", tr("turns", "轮"))
        });
    }
    if let Some(cost) = summary.cost_usd {
        parts.push(format!("${cost:.3}"));
    }
    if let Some(tokens) = summary.output_tokens {
        if tokens > 0 {
            parts.push(format!("{tokens} {}", tr("out", "输出")));
        }
    }
    if let Some(speed) = summary.speed_tps {
        parts.push(format_speed(speed));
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
    clip_text(&format!("{name} {}\n{pretty}", tr("input:", "输入：")), 4000)
}

fn clip_text(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        let mut clipped: String = text.chars().take(max).collect();
        clipped.push('\n');
        clipped.push_str(&tr("… (truncated)", "…（已截断）"));
        clipped
    }
}

fn tool_status_label(status: ToolStatus) -> String {
    match status {
        ToolStatus::Running => tr("Running", "运行中"),
        ToolStatus::AwaitingPermission => tr("Awaiting approval", "等待审批"),
        ToolStatus::Denied => tr("Denied", "已拒绝"),
        ToolStatus::Done => tr("Done", "已完成"),
        ToolStatus::Failed => tr("Failed", "失败"),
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
