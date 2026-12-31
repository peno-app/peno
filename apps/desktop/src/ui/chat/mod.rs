//! Message timeline: virtualized list + rendering for each item kind.

mod markdown;
mod process;
mod thinking;
mod time;
mod tools;
pub(super) mod welcome;

use markdown::{assistant_text, streaming_caret_spec};
use process::{TimelineRow, project_rows};
use thinking::{thinking_dot_spec, thinking_view};
use tools::tool_view;

use std::path::{Path, PathBuf};
use std::time::Duration;

use nsh_base::text_view::{
    Block, CodeBlock, Document, Image as TextViewImage, ImageLength, MarkdownOptions,
    TextViewClasses, TextViewCodeAction, TextViewImageContext, TextViewLinks,
};
use nsh_base::theme;
use nsh_base::{button, collapsible, tooltip};
use nsh_core::LiveRegion;
use nsh_core::element::{ImageSrc, svg};
use nsh_core::prelude::*;

use crate::agent::reducer::{NoticeTone, ToolStatus, TurnSummary};
use crate::i18n::{chinese, tr};
use crate::state::{ItemData, ItemSlot, SessionModel, SessionStatus, Store};
use crate::ui::controls::{Button, ButtonTone, ControlSize, IconButton, IconButtonTone, RowButton};
use crate::ui::format::{format_speed, format_tokens, format_tokens_exact};

// Stroke icons (lucide-style, `currentColor` follows the theme).
const CIRCLE_CHECK_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="m9 12 2 2 4-4"/></svg>"#;
const CIRCLE_X_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="m15 9-6 6"/><path d="m9 9 6 6"/></svg>"#;
const CIRCLE_ALERT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><line x1="12" y1="8" x2="12" y2="12"/><line x1="12" y1="16" x2="12.01" y2="16"/></svg>"#;
const CIRCLE_SLASH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="m4.9 4.9 14.2 14.2"/></svg>"#;
const COPY_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/></svg>"#;
const COPY_CHECK_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"/></svg>"#;
const ARROW_DOWN_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 5v14"/><path d="m19 12-7 7-7-7"/></svg>"#;
const CHEVRON_RIGHT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"#;

fn stroke_icon(markup: &'static str, size: f32) -> impl IntoElement {
    svg(ImageSrc::svg_markup(markup))
        .flex_none()
        .w(px(size))
        .h(px(size))
}

pub fn messages(store: Store, session: SessionModel) -> impl IntoElement {
    // Links normally read `theme().primary` (charcoal); give them our warm
    // accent ink so links read as links on light/dark surfaces.
    provide_context(nsh_base::text_view::TextViewParts::new().part(
        nsh_base::text_view::TextViewPart::Link,
        |s| {
            s.text_color(crate::ui::theme::accent_ink)
                .text_decoration_color(move || crate::ui::theme::accent_ink().opacity(0.45))
        },
    ));
    let items = session.items;
    let status = computed(move || session.meta.with(|meta| meta.status));
    // Grouping depends only on item kinds and settle state, so it re-runs on
    // appends/history loads or status flips, never on unrelated meta updates,
    // streaming text deltas or tool result updates.
    let rows = computed(move || {
        items.with(|list| project_rows(list, status.get() == SessionStatus::Idle))
    });
    let workspace = store.session_cwd(session.id).unwrap_or_default();
    let provider = computed(move || session.meta.with(|meta| meta.provider));
    let bot = computed(move || {
        let id = session.meta.with(|meta| meta.bot_id)?;
        store.bots_signal().with(|bots| {
            bots.iter()
                .find(|b| b.id == id)
                .map(|b| (b.name.clone(), b.avatar_id().to_owned()))
        })
    });
    let scroll_ref = element_ref();
    let at_end = signal(true);
    // Arm big-step follow animations only after the first content is laid
    // out, so opening a session jumps to the latest message instead of
    // animating the transcript filling in.
    let follow_animated = signal(false);
    let pending =
        computed(move || status.get() == SessionStatus::Running && !session.active_output.get());
    const FOLLOW_THRESHOLD: f32 = 120.0;
    view()
        .flex_1()
        .w_full()
        .relative()
        .flex_col()
        .child(
            list(
                move || rows.with(Vec::len) + usize::from(pending.get()),
                move |at| {
                    let row_workspace = workspace.clone();
                    // Recycled cells follow their slot, not every append to the list.
                    // A text delta is observed only by the bound message body.
                    let cell = computed(move || {
                        let index = at.index();
                        rows.with(|list| {
                            let row = list.get(index)?.clone();
                            let previous = index.checked_sub(1).and_then(|i| list.get(i));
                            let next = list.get(index + 1);
                            let starts = row.is_response()
                                && !previous.is_some_and(TimelineRow::is_response);
                            let continues =
                                row.is_response() && next.is_some_and(TimelineRow::is_response);
                            Some((row, starts, continues, index == 0))
                        })
                    });
                    view()
                        .w_full()
                        .child(crate::ui::chat_column().child(dynamic(move || {
                            let Some((row, starts, continues, first)) = cell.get() else {
                                return if pending.get() {
                                    pending_assistant_view(session).into_element()
                                } else {
                                    view().into_element()
                                };
                            };
                            let top = if first {
                                40.0
                            } else if starts {
                                12.0
                            } else if row.is_user() {
                                24.0
                            } else {
                                8.0
                            };
                            let mut body = view().w_full().relative().pt(px(top)).pb_2();
                            if row.is_response() {
                                if continues || row.is_process() {
                                    body = body.child(trace_line(
                                        if starts { top + 36.0 } else { 0.0 },
                                        if continues { 0.0 } else { 24.0 },
                                    ));
                                }
                                if starts {
                                    body = body.child(byline(row.first_slot(), provider, bot));
                                }
                            }
                            body.child(row_view(row, store, row_workspace.clone()))
                                .into_element()
                        })))
                },
            )
            .test_id("conversation-timeline")
            .keys(move || {
                rows.with(|rows| {
                    rows.iter()
                        .map(|row| Some(row.first_slot().key))
                        .chain(pending.get().then_some(None))
                        .collect::<Vec<_>>()
                })
            })
            .estimated_item_size(px(96.0))
            .initial_scroll_at_end()
            .follow_end(px(FOLLOW_THRESHOLD))
            .follow_end_animated(move || follow_animated.get() && !reduce_motion())
            .element_ref(&scroll_ref)
            .on_content_size_change(move |_: &Size<Points>| {
                if !follow_animated.get_untracked() && items.with_untracked(Vec::len) > 0 {
                    follow_animated.set(true);
                }
            })
            .on_scroll(move |event: &ScrollEvent| {
                let distance =
                    event.content_size.height.0 - (event.offset.y.0 + event.size.height.0);
                let next = distance <= FOLLOW_THRESHOLD;
                if at_end.get_untracked() != next {
                    at_end.set(next);
                }
            })
            .empty(
                view()
                    .w_full()
                    .pt(px(80.0))
                    .flex_col()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        text(move || tr("Start a new conversation", "开始一段新对话"))
                            .text_size(px(15.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().foreground),
                    )
                    .child(
                        text(move || {
                            tr(
                                "Send a message below to start the conversation.",
                                "在下方输入消息，Agent 会在当前项目目录中开始工作。",
                            )
                        })
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground),
                    ),
            )
            .flex_1()
            .w_full(),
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
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(move || theme().border)
                            .bg(move || theme().card)
                            .shadow_sm()
                            .hover(|s| s.bg(move || theme().accent))
                            .focus_visible(|s| {
                                s.outline(px(2.0)).outline_color(move || theme().ring)
                            })
                            .active(|s| s.opacity(0.7))
                            .on_press(move || scroll_ref.scroll_to_end(!reduce_motion()))
                            .child(
                                view()
                                    .text_color(crate::ui::theme::accent_ink())
                                    .child(stroke_icon(ARROW_DOWN_ICON, 14.0)),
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

fn item_view(
    slot: ItemSlot,
    store: Store,
    workspace: PathBuf,
    final_answer: bool,
    turn_result: Option<ItemSlot>,
) -> impl IntoElement {
    // An item's kind never changes (each item owns one signal; only content/status is updated).
    let kind = slot.data.with_untracked(|data| match data {
        ItemData::User { .. } => 0,
        ItemData::Assistant { .. } => 1,
        ItemData::Thinking { .. } => 2,
        ItemData::Tool(_) => 3,
        ItemData::Notice { .. } => 4,
        ItemData::TurnResult(_) => 5,
        ItemData::ModelSwitch { .. } => 6,
    });
    match kind {
        0 => user_view(slot, store).into_element(),
        1 => assistant_view(slot, store, workspace, final_answer, turn_result).into_element(),
        2 => thinking_view(slot).into_element(),
        3 => tool_view(slot, store).into_element(),
        4 => notice_view(slot).into_element(),
        6 => model_switch_view(slot).into_element(),
        _ => turn_result_view(slot).into_element(),
    }
}

fn row_view(row: TimelineRow, store: Store, workspace: PathBuf) -> impl IntoElement {
    match row {
        TimelineRow::Item {
            slot,
            final_answer,
            turn_result,
        } => item_view(slot, store, workspace, final_answer, turn_result).into_element(),
        TimelineRow::Process(group) => process::process_view(group, store).into_element(),
    }
}

// One 32 pt lane carries the byline, process steps and completion mark.
// The same inset aligns prose and expanded tool output across recycled cells.
const BODY_INSET: f32 = 60.0;

fn trace_line(top: f32, bottom: f32) -> impl IntoElement {
    view()
        .absolute()
        .top(px(top))
        .bottom(px(bottom))
        .left_4()
        .w(px(1.0))
        .bg(move || theme().input)
        .pointer_events(PointerEvents::None)
}

fn byline(
    slot: ItemSlot,
    provider: Memo<crate::agent::provider::ProviderKind>,
    bot: Memo<Option<(String, String)>>,
) -> impl IntoElement {
    view()
        .test_id(&format!("byline-{}", slot.key))
        .w_full()
        .mb_2()
        .flex_row()
        .items_center()
        .gap_3()
        .child(
            view()
                .w(px(BODY_INSET - 12.0))
                .items_start()
                .child(dynamic(move || {
                    if let Some((_, avatar)) = bot.get() {
                        crate::ui::bot_avatars::avatar_view(&avatar, 32.0).into_element()
                    } else {
                        crate::ui::controls::agent_icon_tile(provider.get(), 32.0).into_element()
                    }
                })),
        )
        .child(
            text(move || {
                bot.with(|b| b.as_ref().map(|(name, _)| name.clone()))
                    .unwrap_or_else(|| provider.get().display_name().to_owned())
            })
            .text_size(px(15.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(move || theme().foreground)
            .truncate(),
        )
        .child(slot.created_at_ms.filter(|&ms| ms > 0).map(|ms| {
            text(move || time::format_clock_time(ms))
                .text_size(px(13.0))
                .text_color(move || theme().muted_foreground)
        }))
}

/// Assistant-side waiting bubble shown while the turn is running but has no
/// live streamed text, thinking, or tool activity on screen yet.
fn pending_assistant_view(session: SessionModel) -> impl IntoElement {
    let dots = [motion(), motion(), motion()];
    effect(move || {
        if reduce_motion() {
            for dot in &dots {
                dot.reset();
            }
        } else {
            for (index, dot) in dots.iter().enumerate() {
                dot.entering(thinking_dot_spec(index));
            }
        }
    });
    let after_output = computed(move || {
        session.items.with(|slots| {
            slots
                .iter()
                .rev()
                .find_map(|slot| {
                    slot.data.with_untracked(|data| match data {
                        ItemData::User { .. } => Some(false),
                        ItemData::Assistant { .. }
                        | ItemData::Thinking { .. }
                        | ItemData::Tool(_) => Some(true),
                        ItemData::Notice { .. }
                        | ItemData::TurnResult(_)
                        | ItemData::ModelSwitch { .. } => None,
                    })
                })
                .unwrap_or(false)
        })
    });
    let label = move || {
        if after_output.get() {
            tr("Thinking…", "正在思考…")
        } else {
            let name = session.meta.with(|meta| meta.provider.display_name());
            if chinese() {
                format!("正在等待 {name}…")
            } else {
                format!("Waiting for {name}…")
            }
        }
    };
    view()
        .test_id("assistant-pending")
        .w_full()
        .py(px(4.0))
        .flex_row()
        .items_center()
        .child(
            view()
                .role(AccessibilityRole::Status)
                .accessibility_live_region(|| LiveRegion::Polite)
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .px(px(4.0))
                .py(px(4.0))
                .child(
                    view()
                        .flex_none()
                        .w(px(18.0))
                        .h(px(18.0))
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .gap(px(3.0))
                        .children(dots.iter().map(|dot| {
                            view()
                                .w(px(4.0))
                                .h(px(4.0))
                                .rounded(px(2.0))
                                .bg(crate::ui::theme::brand_accent)
                                .bind_motion(dot)
                        })),
                )
                .child(
                    text(label)
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
}

fn user_view(slot: ItemSlot, store: Store) -> impl IntoElement {
    let data = slot.data;
    let hovered = signal(false);
    let has_time = slot.created_at_ms.is_some_and(|ms| ms > 0);
    let has_text = computed(move || {
        data.with(|item| match item {
            ItemData::User { text, .. } => !text.trim().is_empty(),
            _ => false,
        })
    });
    let test_id = format!("message-{}", slot.key);
    view()
        .test_id(&test_id)
        .group()
        .on_mouse_enter(move |_: &MouseEvent| hovered.set(true))
        .on_mouse_leave(move |_: &MouseEvent| hovered.set(false))
        .w_full()
        .flex_col()
        .items_end()
        .child(
            view()
                .max_w(relative(0.78))
                .px(px(22.0))
                .py(px(14.0))
                .rounded_2xl()
                .border_curve(BorderCurve::Continuous)
                .bg(move || theme().secondary)
                .flex_col()
                .gap(px(8.0))
                .child(when(
                    move || {
                        data.with(|item| match item {
                            ItemData::User { attachments, .. } => !attachments.is_empty(),
                            _ => false,
                        })
                    },
                    move || {
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.0))
                            .child(each(
                                move || {
                                    data.with(|item| match item {
                                        ItemData::User { attachments, .. } => attachments.clone(),
                                        _ => Vec::new(),
                                    })
                                },
                                |attachment: &crate::agent::events::MessageAttachment| {
                                    format!(
                                        "{}:{}:{}",
                                        attachment.name, attachment.size, attachment.mime
                                    )
                                },
                                move |attachment, _| user_attachment_view(store, attachment.get()),
                            ))
                    },
                ))
                .child(
                    text(move || {
                        data.with(|item| match item {
                            ItemData::User { text, .. } => text.clone(),
                            _ => String::new(),
                        })
                    })
                    .text_size(px(15.0))
                    .line_height(px(22.0))
                    .text_color(move || theme().secondary_foreground)
                    .select_text(),
                ),
        )
        .child(when(
            move || has_text.get() || has_time,
            move || {
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .mt(px(4.0))
                    .mr(px(2.0))
                    .opacity(0.0)
                    .pointer_events(PointerEvents::None)
                    .group_hover(|s| s.opacity(1.0).pointer_events(PointerEvents::Auto))
                    .group_focus_within(|s| s.opacity(1.0).pointer_events(PointerEvents::Auto))
                    .transition_opacity()
                    .duration(move || if reduce_motion() { 0.0_f32 } else { 150.0_f32 })
                    .child(when(
                        move || has_time,
                        move || message_time_view(slot, store, hovered),
                    ))
                    .child(when(
                        move || has_text.get(),
                        move || {
                            copy_icon_action("Copy message", "复制消息", move || {
                                data.with(|item| match item {
                                    ItemData::User { text, .. } => text.clone(),
                                    _ => String::new(),
                                })
                            })
                        },
                    ))
            },
        ))
}

fn user_attachment_view(
    store: Store,
    attachment: crate::agent::events::MessageAttachment,
) -> impl IntoElement {
    use crate::agent::events::AttachmentKind;
    if attachment.kind == AttachmentKind::Image
        && let Some(preview) = attachment.preview.clone()
    {
        let src = preview.clone();
        let alt = attachment.name.clone();
        let alt_for_press = alt.clone();
        let accessibility = format!("{} {}", tr("View image", "查看图片"), attachment.name);
        return button()
            .test_id("message-image")
            .accessibility_label(move || Some(SharedString::from(accessibility.clone())))
            .flex_none()
            .w(px(160.0))
            .h(px(160.0))
            .rounded_2xl()
            .overflow_hidden()
            .border_1()
            .border_color(move || theme().border)
            .bg(move || theme().muted)
            .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
            .hover(|s| s.opacity(0.9))
            .active(|s| s.opacity(0.75))
            .on_press(move || store.open_image_preview(preview.clone(), alt_for_press.clone()))
            .child(
                image(src)
                    .w_full()
                    .h_full()
                    .object_fit(ResizeMode::Cover)
                    .accessible(true)
                    .label(alt),
            )
            .into_element();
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

fn assistant_view(
    slot: ItemSlot,
    store: Store,
    workspace: PathBuf,
    final_answer: bool,
    turn_result: Option<ItemSlot>,
) -> impl IntoElement {
    let data = slot.data;
    let hovered = signal(false);
    let has_time = slot.created_at_ms.is_some_and(|ms| ms > 0);
    let stats = computed(move || turn_result_line(turn_result, false));
    let stats_exact = computed(move || turn_result_line(turn_result, true));
    let streaming = computed(move || {
        data.with(|item| {
            matches!(
                item,
                ItemData::Assistant {
                    streaming: true,
                    ..
                }
            )
        })
    });
    let has_text = computed(move || {
        data.with(|item| match item {
            ItemData::Assistant { text, .. } => !text.trim().is_empty(),
            _ => false,
        })
    });
    // Mirrors the competitors: only the turn's final reply gets Copy, never
    // commentary between tool calls, and never while it is still streaming.
    let show_copy = computed(move || final_answer && !streaming.get() && has_text.get());
    let show_footer = show_copy;
    let caret = motion();
    effect(move || {
        if streaming.get() && !reduce_motion() {
            caret.entering(streaming_caret_spec());
        } else {
            caret.reset();
        }
    });
    let workspace_streaming = workspace.clone();
    let workspace_idle = workspace;
    let test_id = format!("message-{}", slot.key);
    view()
        .test_id(&test_id)
        .group()
        .on_mouse_enter(move |_: &MouseEvent| hovered.set(true))
        .on_mouse_leave(move |_: &MouseEvent| hovered.set(false))
        .w_full()
        .py(px(4.0))
        .flex_col()
        .items_start()
        .gap(px(8.0))
        .pl(px(BODY_INSET))
        .child(when(
            move || show_copy.get() && turn_result.is_some(),
            move || {
                view()
                    .absolute()
                    .left_0()
                    .top_0()
                    .size(px(32.0))
                    .items_center()
                    .justify_center()
                    .bg(move || theme().background)
                    .text_color(crate::ui::theme::success_color)
                    .child(stroke_icon(COPY_CHECK_ICON, 17.0))
            },
        ))
        .child(
            view().w_full().child(
                when(
                    move || streaming.get(),
                    move || {
                        assistant_text(store, workspace_streaming.clone(), data, true, caret)
                            .into_element()
                    },
                )
                .otherwise(move || {
                    assistant_text(store, workspace_idle.clone(), data, false, caret).into_element()
                }),
            ),
        )
        .child(when(
            move || show_footer.get(),
            move || {
                view()
                    .flex_row()
                    .items_center()
                    .w_full()
                    .gap_2()
                    .mt_1()
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .opacity(0.0)
                            .pointer_events(PointerEvents::None)
                            .group_hover(|s| s.opacity(1.0).pointer_events(PointerEvents::Auto))
                            .group_focus_within(|s| {
                                s.opacity(1.0).pointer_events(PointerEvents::Auto)
                            })
                            .transition_opacity()
                            .duration(move || if reduce_motion() { 0.0_f32 } else { 150.0_f32 })
                            .child(when(
                                move || show_copy.get(),
                                move || {
                                    copy_icon_action("Copy reply", "复制回复", move || {
                                        data.with(|item| match item {
                                            ItemData::Assistant { text, .. } => text.clone(),
                                            _ => String::new(),
                                        })
                                    })
                                },
                            ))
                            .child(when(
                                move || has_time,
                                move || message_time_view(slot, store, hovered),
                            ))
                            .child(when(
                                move || !stats.get().is_empty(),
                                move || {
                                    let stats_test_id = format!("message-stats-{}", slot.key);
                                    let tooltip_id = format!("message-stats-tooltip-{}", slot.key);
                                    view()
                                        .test_id(&stats_test_id)
                                        .flex_row()
                                        .items_center()
                                        .gap(px(4.0))
                                        .min_w(px(0.0))
                                        .tooltip(
                                            tooltip()
                                                .placement(Placement::Top)
                                                .offset(Points(6.0))
                                                .child(footer_tooltip_bubble(
                                                    Some(&tooltip_id),
                                                    move || stats_exact.get(),
                                                )),
                                        )
                                        .flex_shrink(1.0)
                                        .child(
                                            text(move || stats.get())
                                                .min_w(px(0.0))
                                                .truncate()
                                                .text_size(px(12.0))
                                                .text_color(move || theme().muted_foreground),
                                        )
                                },
                            )),
                    )
            },
        ))
}

fn message_time_view(slot: ItemSlot, store: Store, hovered: Signal<bool>) -> impl IntoElement {
    let Some(created_at_ms) = slot.created_at_ms.filter(|ms| *ms > 0) else {
        return view().into_element();
    };
    let clock = store.clock_signal();
    let relative = computed(move || {
        if hovered.get() {
            clock.get();
        }
        time::format_relative_message_time(created_at_ms, time::now_unix_millis())
    });
    let absolute = time::format_absolute_message_time(created_at_ms);
    let test_id = format!("message-time-{}", slot.key);
    let tooltip_id = format!("message-time-tooltip-{}", slot.key);
    view()
        .test_id(&test_id)
        .flex_none()
        .h(px(24.0))
        .items_center()
        .justify_center()
        .px(px(4.0))
        .tooltip(
            tooltip()
                .placement(Placement::Top)
                .offset(Points(6.0))
                .child(footer_tooltip_bubble(Some(&tooltip_id), move || {
                    absolute.clone()
                })),
        )
        .child(
            text(move || relative.get())
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground),
        )
        .into_element()
}

/// A small hover/ghost button that copies `text` and confirms with
/// "Copied" for a moment.
fn copy_action(
    label_en: &'static str,
    label_zh: &'static str,
    content: impl Fn() -> String + 'static,
) -> impl IntoElement {
    copy_button(label_en, label_zh, content, false)
}

/// Icon-only variant for the message footer.
fn copy_icon_action(
    label_en: &'static str,
    label_zh: &'static str,
    content: impl Fn() -> String + 'static,
) -> impl IntoElement {
    copy_button(label_en, label_zh, content, true)
}

fn footer_tooltip_bubble(
    test_id: Option<&str>,
    label: impl Fn() -> String + 'static,
) -> impl IntoElement {
    let mut bubble = view()
        .px(px(9.0))
        .py(px(6.0))
        .rounded(px(8.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.4))
        .bg(move || theme().card.opacity(0.96));
    if let Some(test_id) = test_id {
        bubble = bubble.test_id(test_id);
    }
    bubble.child(
        text(label)
            .text_size(px(13.0))
            .text_color(move || theme().foreground),
    )
}

fn copy_tooltip(
    label_en: &'static str,
    label_zh: &'static str,
    copied: Signal<bool>,
) -> impl IntoElement {
    footer_tooltip_bubble(None, move || {
        if copied.get() {
            tr("Copied", "已复制")
        } else {
            tr(label_en, label_zh)
        }
    })
}

fn copy_button(
    label_en: &'static str,
    label_zh: &'static str,
    content: impl Fn() -> String + 'static,
    icon_only: bool,
) -> impl IntoElement {
    let copied = signal(false);
    let generation = signal(0u32);
    let on_press: std::rc::Rc<dyn Fn()> = std::rc::Rc::new(move || {
        let value = content();
        if value.is_empty() {
            return;
        }
        drop(set_clipboard_text(value));
        copied.set(true);
        let next = generation.get_untracked().wrapping_add(1);
        generation.set(next);
        drop(set_timeout(Duration::from_millis(1400), move || {
            if generation.get_untracked() == next {
                copied.set(false);
            }
        }));
    });
    if icon_only {
        let on_press_icon = on_press;
        view()
            .flex_none()
            .tooltip(
                tooltip()
                    .placement(Placement::Top)
                    .offset(Points(6.0))
                    .child(copy_tooltip(label_en, label_zh, copied)),
            )
            .child(
                IconButton::new(
                    "",
                    move || {
                        if copied.get() {
                            format!("{} — {}", tr(label_en, label_zh), tr("copied", "已复制"))
                        } else {
                            tr(label_en, label_zh).to_owned()
                        }
                    },
                    dynamic(move || {
                        if copied.get() {
                            view()
                                .text_color(crate::ui::theme::accent_ink())
                                .child(stroke_icon(COPY_CHECK_ICON, 14.0))
                                .into_element()
                        } else {
                            view()
                                .text_color(move || theme().muted_foreground)
                                .child(stroke_icon(COPY_ICON, 14.0))
                                .into_element()
                        }
                    }),
                )
                .size(ControlSize::Sm)
                .tone(IconButtonTone::Default)
                .on_press(move || on_press_icon())
                .into_element(),
            )
            .into_element()
    } else {
        let on_press_text = on_press;
        Button::new(move || {
            if copied.get() {
                tr("Copied", "已复制").to_owned()
            } else {
                tr("Copy", "复制").to_owned()
            }
        })
        .size(ControlSize::Xs)
        .tone(ButtonTone::Ghost)
        .on_press(move || on_press_text())
        .into_element()
        .into_element()
    }
}

/// A chevron that turns down when `open` and returns when closed.
fn disclosure_chevron(open: impl IntoReactive<bool>) -> impl IntoElement {
    let open = open.into_reactive();
    let angle = animated_value(0.0);
    effect(move || {
        let target = if open.get() { 90.0 } else { 0.0 };
        if reduce_motion() {
            angle.set(target);
        } else {
            let _ = angle.timing(target, 140.0, Easing::EaseOut);
        }
    });
    view()
        .flex_none()
        .w(px(14.0))
        .h(px(14.0))
        .items_center()
        .justify_center()
        .text_color(move || theme().muted_foreground)
        .bind_rotate(&angle)
        .child(stroke_icon(CHEVRON_RIGHT_ICON, 13.0))
}

fn notice_view(slot: ItemSlot) -> impl IntoElement {
    let data = slot.data;
    view().w_full().py(px(4.0)).child(
        text(move || {
            data.with(|item| match item {
                ItemData::Notice { text, .. } => text.clone(),
                _ => String::new(),
            })
        })
        .role(move || {
            data.with(|item| match item {
                ItemData::Notice {
                    tone: NoticeTone::Error,
                    ..
                } => AccessibilityRole::Alert,
                _ => AccessibilityRole::Status,
            })
        })
        .accessibility_live_region(move || {
            data.with(|item| match item {
                ItemData::Notice {
                    tone: NoticeTone::Error,
                    ..
                } => LiveRegion::Assertive,
                _ => LiveRegion::Polite,
            })
        })
        .text_size(px(12.0))
        .text_color(move || {
            data.with(|item| match item {
                ItemData::Notice { tone, .. } => match tone {
                    NoticeTone::Info => theme().muted_foreground,
                    NoticeTone::Warning => theme().muted_foreground,
                    NoticeTone::Error => theme().destructive,
                },
                _ => theme().muted_foreground,
            })
        }),
    )
}

/// A quiet line across the transcript naming the models switched between.
fn model_switch_view(slot: ItemSlot) -> impl IntoElement {
    let label = slot.data.with_untracked(|item| match item {
        ItemData::ModelSwitch { from, to } => peno_chat_presentation::model_switch_label(from, to),
        _ => String::new(),
    });
    let line = || view().h(px(1.0)).flex_grow(1.0).bg(move || theme().border);
    view()
        .w_full()
        .py(px(8.0))
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .child(line())
        .child(
            text(label)
                .role(AccessibilityRole::Status)
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground),
        )
        .child(line())
}

fn turn_result_view(slot: ItemSlot) -> impl IntoElement {
    let data = slot.data;
    view().w_full().py(px(6.0)).flex_col().gap(px(2.0)).child(
        text(move || {
            data.with(|item| match item {
                ItemData::TurnResult(summary) => turn_summary_line(summary),
                _ => String::new(),
            })
        })
        .text_size(px(12.0))
        .text_color(move || {
            data.with(|item| match item {
                ItemData::TurnResult(summary) if summary.is_error => theme().destructive,
                _ => theme().muted_foreground,
            })
        }),
    )
}

fn turn_summary_line(summary: &TurnSummary) -> String {
    if let Some(note) = &summary.note {
        return note.clone();
    }
    turn_stats_line(summary)
}

fn turn_stats_line(summary: &TurnSummary) -> String {
    turn_stats_line_with(summary, format_tokens)
}

fn turn_stats_exact_line(summary: &TurnSummary) -> String {
    turn_stats_line_with(summary, format_tokens_exact)
}

fn turn_stats_line_with(summary: &TurnSummary, format_count: fn(u64) -> String) -> String {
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
    if let Some(tokens) = summary.output_tokens
        && tokens > 0
    {
        parts.push(format!(
            "{} {} tokens",
            tr("Output", "输出"),
            format_count(tokens)
        ));
    }
    if let Some(speed) = summary.speed_tps {
        parts.push(format_speed(speed));
    }
    parts.join(" · ")
}

fn turn_result_line(turn_result: Option<ItemSlot>, exact: bool) -> String {
    turn_result
        .map(|slot| {
            slot.data.with(|data| match data {
                ItemData::TurnResult(summary) if exact => turn_stats_exact_line(summary),
                ItemData::TurnResult(summary) => turn_stats_line(summary),
                _ => String::new(),
            })
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::tools::tool_row_label;
    use super::*;
    use serde_json::json;

    #[test]
    fn tool_rows_use_verb_phrases_across_providers() {
        assert_eq!(
            tool_row_label(
                "Bash",
                &json!({"command": "pnpm --version"}),
                ToolStatus::Done
            ),
            "Ran pnpm --version"
        );
        assert_eq!(
            tool_row_label(
                "Bash",
                &json!({"command": "pnpm install --frozen-lockfile"}),
                ToolStatus::Failed
            ),
            "Failed to run pnpm install --frozen-lockfile"
        );
        assert_eq!(
            tool_row_label(
                "Read",
                &json!({"file_path": "src/lib.rs"}),
                ToolStatus::Done
            ),
            "Read src/lib.rs"
        );
        assert_eq!(
            tool_row_label("write", &json!({"path": "note.txt"}), ToolStatus::Done),
            "Wrote note.txt"
        );
        assert_eq!(
            tool_row_label(
                "shell",
                &json!({"command": "touch note.txt"}),
                ToolStatus::AwaitingPermission
            ),
            "Needs approval to run touch note.txt"
        );
        assert_eq!(
            tool_row_label(
                "exec_command",
                &json!({"cmd": ["ls", "-la"]}),
                ToolStatus::Done
            ),
            "Ran ls -la"
        );
        assert_eq!(
            tool_row_label(
                "Write",
                &json!({"file_path": "/example/project/note.txt"}),
                ToolStatus::AwaitingPermission
            ),
            "Needs approval to write /example/project/note.txt"
        );
        assert_eq!(
            tool_row_label("Edit", &json!({"file_path": "a.rs"}), ToolStatus::Denied),
            "Denied: edit a.rs"
        );
        assert_eq!(
            tool_row_label("WebSearch", &json!({"query": "rust"}), ToolStatus::Done),
            "Searched rust"
        );
        assert_eq!(
            tool_row_label(
                "WebFetch",
                &json!({"url": "https://example.com"}),
                ToolStatus::Done
            ),
            "Fetched https://example.com"
        );
        assert_eq!(
            tool_row_label(
                "apply_patch",
                &json!({"file_path": "a.rs"}),
                ToolStatus::Done
            ),
            "Edited a.rs"
        );
    }

    #[test]
    fn unknown_tools_keep_name_and_summary() {
        let label = tool_row_label(
            "custom_tool",
            &json!({"query": "hello"}),
            ToolStatus::Failed,
        );
        assert!(label.starts_with("Failed · custom_tool"), "{label}");
        assert!(label.contains("hello"), "{label}");
    }

    #[test]
    fn thought_duration_label_rounds_seconds() {
        let labels = crate::i18n::process_labels();
        assert_eq!(labels.thinking(false, Some(0)), "Thought for <1s");
        assert_eq!(labels.thinking(false, Some(4_600)), "Thought for 5s");
    }

    fn turn_summary(output_tokens: Option<u64>) -> TurnSummary {
        TurnSummary {
            subtype: "success".into(),
            is_error: false,
            cost_usd: None,
            duration_ms: None,
            num_turns: None,
            output_tokens,
            speed_tps: None,
            note: None,
        }
    }

    #[test]
    fn turn_stats_compact_large_output_tokens() {
        assert_eq!(
            turn_stats_line(&turn_summary(Some(1_183_329))),
            "Output 1.2M tokens"
        );
    }

    #[test]
    fn turn_stats_tooltip_line_keeps_exact_output_tokens() {
        let mut summary = turn_summary(Some(1_183_329));
        summary.duration_ms = Some(12_340);
        summary.num_turns = Some(1);
        summary.cost_usd = Some(0.1234);
        summary.speed_tps = Some(45.24);
        assert_eq!(
            turn_stats_exact_line(&summary),
            "12.3s · 1 turn · $0.123 · Output 1,183,329 tokens · 45.2 tok/s"
        );
    }
}
