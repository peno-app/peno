//! Message timeline: virtualized list + rendering for each item kind.

use std::path::{Path, PathBuf};
use std::time::Duration;

use nsh_base::text_view::{
    Block, CodeBlock, Document, Image as TextViewImage, ImageLength, MarkdownOptions,
    TextViewClasses, TextViewCodeAction, TextViewImageContext, TextViewLinks,
};
use nsh_base::theme;
use nsh_base::{button, collapsible};
use nsh_core::element::{ImageSrc, svg};
use nsh_core::prelude::*;
use nsh_core::LiveRegion;

use crate::agent::reducer::{NoticeTone, ToolStatus, TurnSummary};
use crate::i18n::{chinese, tr};
use crate::ui::format_speed;
use crate::state::{ItemData, ItemSlot, SessionModel, SessionStatus, Store};

// Stroke icons (lucide-style, `currentColor` follows the theme).
const CIRCLE_CHECK_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="m9 12 2 2 4-4"/></svg>"#;
const CIRCLE_X_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="m15 9-6 6"/><path d="m9 9 6 6"/></svg>"#;
const CIRCLE_ALERT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><line x1="12" y1="8" x2="12" y2="12"/><line x1="12" y1="16" x2="12.01" y2="16"/></svg>"#;
const CIRCLE_SLASH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="m4.9 4.9 14.2 14.2"/></svg>"#;
const LOADER_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 1 1-6.219-8.56"/></svg>"#;
const CHEVRON_RIGHT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"#;

fn stroke_icon(markup: &'static str, size: f32) -> impl IntoElement {
    svg(ImageSrc::svg_markup(markup))
        .flex_none()
        .w(px(size))
        .h(px(size))
}

pub fn messages(store: Store, session: SessionModel) -> impl IntoElement {
    let items = session.items;
    let workspace = store.session_cwd(session.id).unwrap_or_default();
    let scroll_ref = element_ref();
    let at_end = signal(true);
    // Arm big-step follow animations only after the first content is laid
    // out, so opening a session jumps to the latest message instead of
    // animating the transcript filling in.
    let follow_animated = signal(false);
    let pending = computed(move || {
        session.meta.with(|meta| meta.status) == SessionStatus::Running
            && !session.active_output.get()
    });
    const FOLLOW_THRESHOLD: f32 = 120.0;
    view()
        .flex_1()
        .w_full()
        .relative()
        .flex_col()
        .child(
            list(
                move || items.with(Vec::len) + usize::from(pending.get()),
                move |at| {
                    let row_workspace = workspace.clone();
                    view()
                        .w_full()
                        .px(px(28.0))
                        .child(dynamic(move || {
                            let index = at.index();
                            let item_count = items.with(Vec::len);
                            if pending.get() && index >= item_count {
                                return pending_assistant_view(session).into_element();
                            }
                            match items.with_untracked(|list| list.get(index).copied()) {
                                Some(slot) => {
                                    let data = slot.data.get_untracked();
                                    let previous = if index > 0 {
                                        items.with_untracked(|list| {
                                            list.get(index - 1)
                                                .map(|prev| prev.data.get_untracked())
                                        })
                                    } else {
                                        None
                                    };
                                    let (top, bottom) = row_padding(previous.as_ref(), &data);
                                    view()
                                        .w_full()
                                        .pt(px(top))
                                        .pb(px(bottom))
                                        .child(item_view(slot, store, row_workspace.clone()))
                                        .into_element()
                                }
                                None => view().into_element(),
                            }
                        }))
                },
            )
            .estimated_item_size(px(56.0))
            .initial_scroll_at_end()
            .follow_end(px(FOLLOW_THRESHOLD))
            .follow_end_animated(follow_animated)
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

fn item_view(slot: ItemSlot, store: Store, workspace: PathBuf) -> impl IntoElement {
    // An item's kind never changes (each item owns one signal; only content/status is updated).
    let data = slot.data.get_untracked();
    match data {
        ItemData::User { .. } => user_view(slot, store).into_element(),
        ItemData::Assistant { .. } => assistant_view(slot, store, workspace).into_element(),
        ItemData::Thinking { .. } => thinking_view(slot).into_element(),
        ItemData::Tool(_) => tool_view(slot, store).into_element(),
        ItemData::Notice { .. } => notice_view(slot).into_element(),
        ItemData::TurnResult(_) => turn_result_view(slot).into_element(),
    }
}

fn is_process_item(data: &ItemData) -> bool {
    matches!(data, ItemData::Tool(_) | ItemData::Thinking { .. })
}

/// Consecutive thinking/tool rows form a tight trace while prose keeps more air.
fn row_padding(previous: Option<&ItemData>, current: &ItemData) -> (f32, f32) {
    let current_is_process = is_process_item(current);
    let previous_is_process = previous.is_some_and(is_process_item);
    match (previous_is_process, current_is_process) {
        (true, true) => (2.0, 2.0),
        (false, true) => (8.0, 2.0),
        (true, false) => (14.0, 8.0),
        (false, false) => match current {
            ItemData::User { .. } => (8.0, 6.0),
            _ => (8.0, 8.0),
        },
    }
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
            for slot in slots.iter().rev() {
                match slot.data.get_untracked() {
                    ItemData::User { .. } => return false,
                    ItemData::Assistant { .. }
                    | ItemData::Thinking { .. }
                    | ItemData::Tool(_) => return true,
                    ItemData::Notice { .. } | ItemData::TurnResult(_) => {}
                }
            }
            false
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
                                .bg(move || theme().primary)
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
    view()
        .w_full()
        .flex_row()
        .justify_end()
        .child(
            view()
                .max_w(px(620.0))
                .px(px(16.0))
                .py(px(10.0))
                .rounded(px(18.0))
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
                                    user_attachment_view(store, attachment.get())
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

fn user_attachment_view(
    store: Store,
    attachment: crate::agent::events::MessageAttachment,
) -> impl IntoElement {
    use crate::agent::events::AttachmentKind;
    if attachment.kind == AttachmentKind::Image {
        if let Some(preview) = attachment.preview.clone() {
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
                .rounded(px(10.0))
                .overflow_hidden()
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().muted)
                .cursor_pointer()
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

fn assistant_text(
    store: Store,
    workspace: PathBuf,
    data: Signal<ItemData>,
    streaming: bool,
    caret: Motion,
) -> impl IntoElement {
    let render_workspace = workspace.clone();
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
        .links(TextViewLinks::Open)
        .render_image(move |InContext(image, _): &InContext<TextViewImage, TextViewImageContext>| {
            markdown_image_view(render_workspace.clone(), image.clone())
        })
        .on_image_press(move |image: &TextViewImage| {
            store.open_image_preview(
                resolve_image_src(&image.src, &workspace),
                image.alt.clone(),
            );
        });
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

const MARKDOWN_IMAGE_MAX_HEIGHT: f32 = 360.0;

/// Resolve a Markdown image `src`: URLs and data URIs pass through, local
/// paths become paths (relative ones against the session's working
/// directory).
fn resolve_image_src(src: &str, workspace: &Path) -> String {
    let trimmed = src.trim();
    if trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("data:")
        || trimmed.starts_with("asset:")
        || trimmed.starts_with("blob:")
    {
        return trimmed.to_owned();
    }
    if let Some(rest) = trimmed.strip_prefix("file://") {
        let rest = rest.strip_prefix("localhost").unwrap_or(rest);
        let mut out = Vec::with_capacity(rest.len());
        let bytes = rest.as_bytes();
        let mut index = 0;
        while index < bytes.len() {
            if bytes[index] == b'%' && index + 2 < bytes.len() {
                if let Ok(hex) = std::str::from_utf8(&bytes[index + 1..index + 3]) {
                    if let Ok(value) = u8::from_str_radix(hex, 16) {
                        out.push(value);
                        index += 3;
                        continue;
                    }
                }
            }
            out.push(bytes[index]);
            index += 1;
        }
        return String::from_utf8_lossy(&out).into_owned();
    }
    let path = Path::new(trimmed);
    if path.is_absolute() {
        trimmed.to_owned()
    } else {
        workspace.join(path).to_string_lossy().into_owned()
    }
}

/// Markdown image: capped height (tall screenshots don't dominate the
/// timeline), rounded corners, natural aspect ratio once measured, alt text
/// when it fails to load.
fn markdown_image_view(workspace: PathBuf, image: TextViewImage) -> AnyElement {
    let src = resolve_image_src(&image.src, &workspace);
    let alt = image.alt.clone();
    let natural = signal(None::<Size<Points>>);
    let failed = signal(false);
    let declared_width = match image.width {
        Some(ImageLength::Points(width)) => Some(width),
        _ => None,
    };
    let declared_height = match image.height {
        Some(ImageLength::Points(height)) => Some(height),
        _ => None,
    };
    if declared_width.is_none() || declared_height.is_none() {
        let src_for_size = src.clone();
        spawn(async move {
            if let Ok(size) = nsh_core::element::image_size(src_for_size).await {
                natural.set(Some(Size::new(
                    px(size.width.0 as f32),
                    px(size.height.0 as f32),
                )));
            }
        });
    }
    let max_height = px(MARKDOWN_IMAGE_MAX_HEIGHT);
    let display_size = move || -> Option<Size<Points>> {
        let base = match (declared_width, declared_height) {
            (Some(width), Some(height)) => Some(Size::new(width, height)),
            (Some(width), None) => natural.get().map(|size| {
                let height = if size.width > px(0.0) {
                    px(width.0 * size.height.0 / size.width.0)
                } else {
                    size.height
                };
                Size::new(width, height)
            }),
            (None, Some(height)) => natural.get().map(|size| {
                let width = if size.height > px(0.0) {
                    px(height.0 * size.width.0 / size.height.0)
                } else {
                    size.width
                };
                Size::new(width, height)
            }),
            (None, None) => natural.get(),
        }?;
        if base.width <= px(0.0) || base.height <= px(0.0) {
            return None;
        }
        let scale = if base.height > max_height {
            max_height.0 / base.height.0
        } else {
            1.0
        };
        Some(Size::new(
            px(base.width.0 * scale),
            px(base.height.0 * scale),
        ))
    };
    let aspect = move || display_size().map(|size| size.width / size.height);
    let box_width = move || -> Length {
        if failed.get() {
            return Length::Auto;
        }
        match display_size() {
            Some(size) => size.width.into(),
            // While the natural size is measured (or where it cannot be),
            // preview the image in a bounded box instead of collapsing it.
            None => px(260.0).into(),
        }
    };
    let alt_for_image = alt.clone();
    let alt_for_fallback = alt.clone();
    let title = image.title.clone();
    let el = nsh_core::element::image(src.clone())
        .on_error(move |_: &str| failed.set(true))
        .object_fit(ResizeMode::Contain)
        .rounded(px(8.0))
        .w(move || -> Length {
            if failed.get() {
                px(0.0).into()
            } else {
                relative(1.0).into()
            }
        })
        .h(move || -> Length {
            if aspect().is_some() {
                Length::Auto
            } else {
                px(180.0).into()
            }
        })
        .aspect_ratio(move || aspect().unwrap_or(1.0))
        .accessible(true)
        .label(alt_for_image)
        .when_some(title, |el, title| el.hint(title));
    view()
        .test_id("markdown-image")
        .w(box_width)
        .max_w(relative(1.0))
        .rounded(px(8.0))
        .overflow_hidden()
        .child(el)
        .child(when(
            move || failed.get(),
            move || {
                text(alt_for_fallback.clone())
                    .text_size(px(12.0))
                    .text_color(move || theme().muted_foreground)
            },
        ))
        .into_element()
}

fn assistant_view(slot: ItemSlot, store: Store, workspace: PathBuf) -> impl IntoElement {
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
    let workspace_streaming = workspace.clone();
    let workspace_idle = workspace;
    view()
        .group()
        .w_full()
        .py(px(2.0))
        .flex_col()
        .items_start()
        .child(
            when(
                move || streaming.get(),
                move || assistant_text(store, workspace_streaming.clone(), data, true, caret),
            )
            .otherwise(move || assistant_text(store, workspace_idle.clone(), data, false, caret)),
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

fn thinking_label(data: Signal<ItemData>) -> String {
    match data.get() {
        ItemData::Thinking {
            streaming,
            duration_ms,
            ..
        } => {
            if streaming {
                tr("Thinking", "正在思考")
            } else if let Some(duration_ms) = duration_ms {
                thought_duration_label(duration_ms)
            } else {
                tr("Thought process", "思考过程")
            }
        }
        _ => String::new(),
    }
}

fn thought_duration_label(duration_ms: u64) -> String {
    let seconds = duration_ms as f64 / 1000.0;
    if seconds < 1.0 {
        tr("Thought for <1s", "思考了不到 1 秒")
    } else if chinese() {
        format!("思考了 {} 秒", seconds.round() as u64)
    } else {
        format!("Thought for {}s", seconds.round() as u64)
    }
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
        .child(
            collapsible()
                .open(open)
                .reveal(true)
                .content(
                    view()
                        .w_full()
                        .pl(px(13.0))
                        .pb(px(4.0))
                        .pt(px(2.0))
                        .child(
                            view()
                                .w_full()
                                .border_l_1()
                                .border_l_color(move || theme().border)
                                .pl(px(15.0))
                                .py(px(2.0))
                                .child(
                                    view()
                                        .w_full()
                                        .rounded(px(10.0))
                                        .bg(move || theme().muted)
                                        .px(px(12.0))
                                        .py(px(10.0))
                                        .child(
                                            text(move || match data.get() {
                                                ItemData::Thinking { text, .. } => text,
                                                _ => String::new(),
                                            })
                                            .text_size(px(12.5))
                                            .line_height(px(19.0))
                                            .text_color(move || theme().muted_foreground)
                                            .select_text(),
                                        ),
                                ),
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
                                _ => thinking_label(data),
                            }))
                        })
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .px(px(4.0))
                        .py(px(4.0))
                        .rounded(px(7.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(move || theme().muted.opacity(0.55)))
                        .active(|s| s.opacity(0.65))
                        .on_press(move || open.update(|v| *v = !*v))
                        .child(
                            view()
                                .flex_none()
                                .w(px(18.0))
                                .h(px(18.0))
                                .flex_row()
                                .items_center()
                                .justify_center()
                                .child(dynamic(move || {
                                    if streaming.get() {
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
                                            .into_element()
                                    } else {
                                        view()
                                            .text_color(move || theme().muted_foreground)
                                            .child(stroke_icon(CIRCLE_CHECK_ICON, 15.0))
                                            .into_element()
                                    }
                                })),
                        )
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex_row()
                                .items_center()
                                .gap(px(5.0))
                                .child(
                                    text(move || thinking_label(data))
                                        .flex_shrink(1.0)
                                        .truncate()
                                        .text_size(px(13.0))
                                        .text_color(move || theme().muted_foreground),
                                )
                                .child(disclosure_chevron(open)),
                        ),
                ),
        )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToolAction {
    Run,
    Read,
    Write,
    Edit,
    Search,
    Fetch,
    Delegate,
    Other,
}

fn tool_action(name: &str) -> ToolAction {
    let lower = name.trim().to_ascii_lowercase();
    let key = lower.rsplit("__").next().unwrap_or(lower.as_str());
    match key {
        "bash" | "bashoutput" | "shell" | "exec_command" | "run_command" | "execute"
        | "terminal" | "command" | "cmd" | "run_terminal_cmd" => ToolAction::Run,
        "read" | "read_file" | "readfile" | "view" | "open_file" | "cat" => ToolAction::Read,
        "write" | "write_file" | "writefile" | "create_file" | "file_write" | "create" => {
            ToolAction::Write
        }
        "edit" | "edit_file" | "editfile" | "multiedit" | "multi_edit" | "str_replace"
        | "str_replace_editor" | "replace" | "apply_patch" | "patch" | "notebookedit"
        | "notebook_edit" => ToolAction::Edit,
        "glob" | "grep" | "search" | "websearch" | "web_search" | "find" | "ripgrep" | "ls"
        | "list" | "list_files" | "list_dir" | "list_directory" | "search_files" => {
            ToolAction::Search
        }
        "webfetch" | "web_fetch" | "fetch" | "http_get" | "browse" => ToolAction::Fetch,
        "task" | "agent" | "subagent" | "delegate" => ToolAction::Delegate,
        _ => ToolAction::Other,
    }
}

fn input_text(input: &serde_json::Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        let Some(value) = input.get(*key) else {
            continue;
        };
        let text = match value {
            serde_json::Value::String(text) => Some(text.clone()),
            serde_json::Value::Array(items) => {
                let parts: Vec<&str> =
                    items.iter().filter_map(serde_json::Value::as_str).collect();
                (!parts.is_empty()).then(|| parts.join(" "))
            }
            _ => None,
        };
        if let Some(text) = text {
            if !text.trim().is_empty() {
                return Some(text);
            }
        }
    }
    None
}

fn shorten_summary(text: &str, max: usize) -> String {
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.chars().count() <= max {
        normalized
    } else {
        let mut out: String = normalized.chars().take(max).collect();
        out.push('…');
        out
    }
}

fn tool_action_summary(action: ToolAction, name: &str, input: &serde_json::Value) -> String {
    let keys: &[&str] = match action {
        ToolAction::Run => &["command", "cmd", "script"],
        ToolAction::Read | ToolAction::Write | ToolAction::Edit => &[
            "file_path",
            "path",
            "filePath",
            "file",
            "filename",
            "target_file",
            "target",
        ],
        ToolAction::Search => &["pattern", "query", "path", "url"],
        ToolAction::Fetch => &["url", "query"],
        ToolAction::Delegate => &["description", "prompt", "task"],
        ToolAction::Other => &[],
    };
    let raw = input_text(input, keys)
        .unwrap_or_else(|| crate::state::tool_input_summary(name, input));
    let cleaned = raw.trim();
    if matches!(cleaned, "" | "{}" | "null" | "[]") {
        String::new()
    } else {
        shorten_summary(cleaned, 160)
    }
}

fn tool_action_label(action: ToolAction, status: ToolStatus, summary: &str) -> String {
    let (base_en, done_en, running_en, base_zh, done_zh, running_zh) = match action {
        ToolAction::Run => ("run", "Ran", "Running", "运行", "已运行", "正在运行"),
        ToolAction::Read => ("read", "Read", "Reading", "读取", "已读取", "正在读取"),
        ToolAction::Write => ("write", "Wrote", "Writing", "写入", "已写入", "正在写入"),
        ToolAction::Edit => ("edit", "Edited", "Editing", "编辑", "已编辑", "正在编辑"),
        ToolAction::Search => ("search", "Searched", "Searching", "搜索", "已搜索", "正在搜索"),
        ToolAction::Fetch => ("fetch", "Fetched", "Fetching", "获取", "已获取", "正在获取"),
        ToolAction::Delegate => (
            "delegate",
            "Delegated",
            "Delegating",
            "委派",
            "已委派",
            "正在委派",
        ),
        ToolAction::Other => return String::new(),
    };
    let with_summary = |verb: &str| {
        if summary.is_empty() {
            verb.to_owned()
        } else {
            format!("{verb} {summary}")
        }
    };
    if chinese() {
        match status {
            ToolStatus::Done => with_summary(done_zh),
            ToolStatus::Running => with_summary(running_zh),
            ToolStatus::Failed => {
                if summary.is_empty() {
                    format!("{base_zh}失败")
                } else {
                    format!("{base_zh}失败：{summary}")
                }
            }
            ToolStatus::AwaitingPermission => {
                if summary.is_empty() {
                    format!("等待审批：{base_zh}")
                } else {
                    format!("等待审批：{base_zh} {summary}")
                }
            }
            ToolStatus::Denied => {
                if summary.is_empty() {
                    format!("已拒绝：{base_zh}")
                } else {
                    format!("已拒绝：{base_zh} {summary}")
                }
            }
        }
    } else {
        match status {
            ToolStatus::Done => with_summary(done_en),
            ToolStatus::Running => with_summary(running_en),
            ToolStatus::Failed => with_summary(&format!("Failed to {base_en}")),
            ToolStatus::AwaitingPermission => with_summary(&format!("Needs approval to {base_en}")),
            ToolStatus::Denied => with_summary(&format!("Denied: {base_en}")),
        }
    }
}

fn tool_row_label(name: &str, input: &serde_json::Value, status: ToolStatus) -> String {
    let action = tool_action(name);
    let summary = tool_action_summary(action, name, input);
    if action == ToolAction::Other {
        let trimmed = name.trim();
        let base = if summary.is_empty() {
            trimmed.to_owned()
        } else {
            format!("{trimmed} · {summary}")
        };
        return match status {
            ToolStatus::Failed => format!("{} · {base}", tr("Failed", "失败")),
            ToolStatus::AwaitingPermission => {
                format!("{} · {base}", tr("Needs approval", "等待审批"))
            }
            ToolStatus::Denied => format!("{} · {base}", tr("Denied", "已拒绝")),
            _ => base,
        };
    }
    tool_action_label(action, status, &summary)
}

fn tool_row_color(status: ToolStatus) -> AdaptiveColor {
    match status {
        ToolStatus::Failed | ToolStatus::AwaitingPermission => theme().destructive,
        ToolStatus::Running => theme().foreground,
        ToolStatus::Done | ToolStatus::Denied => theme().muted_foreground,
    }
}

fn tool_has_input(input: &serde_json::Value) -> bool {
    match input {
        serde_json::Value::Null => false,
        serde_json::Value::Object(map) => !map.is_empty(),
        serde_json::Value::Array(items) => !items.is_empty(),
        serde_json::Value::String(text) => !text.trim().is_empty(),
        _ => true,
    }
}

fn tool_expanded_content(slot: ItemSlot, store: Store) -> impl IntoElement {
    let data = slot.data;
    view()
        .w_full()
        .pl(px(13.0))
        .pb(px(4.0))
        .pt(px(2.0))
        .child(
            view()
                .w_full()
                .border_l_1()
                .border_l_color(move || theme().border)
                .pl(px(15.0))
                .py(px(2.0))
                .flex_col()
                .gap(px(8.0))
                .child(when(
                    move || match data.get() {
                        ItemData::Tool(tool) => {
                            tool.result.is_some() || tool_has_input(&tool.input)
                        }
                        _ => false,
                    },
                    move || {
                        view()
                            .w_full()
                            .rounded(px(10.0))
                            .bg(move || theme().muted)
                            .px(px(12.0))
                            .py(px(10.0))
                            .flex_col()
                            .gap(px(8.0))
                            .child(when(
                                move || match data.get() {
                                    ItemData::Tool(tool) => tool.result.is_some(),
                                    _ => false,
                                },
                                move || {
                                    view()
                                        .w_full()
                                        .flex_col()
                                        .gap(px(6.0))
                                        .child(
                                            text(move || match data.get() {
                                                ItemData::Tool(tool) => tool
                                                    .result
                                                    .as_deref()
                                                    .map(|result| clip_text(result, 4000))
                                                    .unwrap_or_default(),
                                                _ => String::new(),
                                            })
                                            .font_family("monospace")
                                            .text_size(px(12.5))
                                            .line_height(px(19.0))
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
                                                copy_action(
                                                    "Copy tool output",
                                                    "复制工具输出",
                                                    move || {
                                                        data.with(|item| match item {
                                                            ItemData::Tool(tool) => tool
                                                                .result
                                                                .clone()
                                                                .unwrap_or_default(),
                                                            _ => String::new(),
                                                        })
                                                    },
                                                ),
                                            ),
                                        )
                                },
                            ))
                            .child(when(
                                move || match data.get() {
                                    ItemData::Tool(tool) => tool_has_input(&tool.input),
                                    _ => false,
                                },
                                move || {
                                    text(move || match data.get() {
                                        ItemData::Tool(tool) => tool_input_detail(&tool.input),
                                        _ => String::new(),
                                    })
                                    .font_family("monospace")
                                    .text_size(px(11.5))
                                    .line_height(px(17.0))
                                    .text_color(move || theme().muted_foreground)
                                    .select_text()
                                },
                            ))
                    },
                ))
                .child(when(
                    move || match data.get() {
                        ItemData::Tool(tool) => !tool.images.is_empty(),
                        _ => false,
                    },
                    move || {
                        view()
                            .w_full()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(each(
                                move || match data.get() {
                                    ItemData::Tool(tool) => tool.images,
                                    _ => Vec::new(),
                                },
                                |image: &crate::agent::events::ToolImage| {
                                    use std::hash::{Hash, Hasher};
                                    let mut hasher =
                                        std::collections::hash_map::DefaultHasher::new();
                                    image.mime.hash(&mut hasher);
                                    image.data.hash(&mut hasher);
                                    format!("{:x}", hasher.finish())
                                },
                                move |image, _| tool_image_view(store, image.get()),
                            ))
                    },
                )),
        )
}

fn tool_view(slot: ItemSlot, store: Store) -> impl IntoElement {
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
        if running.get() && !reduce_motion() {
            spin.play(MotionPreset::Spin);
        } else {
            spin.reset();
        }
    });
    view().w_full().child(
        collapsible()
            .open(open)
            .reveal(true)
            .content(tool_expanded_content(slot, store))
            .child(
                button()
                    .expanded(move || Some(open.get()))
                    .accessibility_label(move || {
                        Some(SharedString::from(match data.get() {
                            ItemData::Tool(tool) => format!(
                                "{} {} — {} ({})",
                                tr("Tool", "工具"),
                                tool.name,
                                tool_row_label(&tool.name, &tool.input, tool.status),
                                tool_status_label(tool.status)
                            ),
                            _ => String::new(),
                        }))
                    })
                    .w_full()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(4.0))
                    .py(px(4.0))
                    .rounded(px(7.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(move || theme().muted.opacity(0.55)))
                    .active(|s| s.opacity(0.65))
                    .on_press(move || open.update(|v| *v = !*v))
                    .child(
                        view()
                            .flex_none()
                            .w(px(18.0))
                            .h(px(18.0))
                            .items_center()
                            .justify_center()
                            .bind_motion(&spin)
                            .child(dynamic(move || {
                                let status = match data.get() {
                                    ItemData::Tool(tool) => tool.status,
                                    _ => ToolStatus::Done,
                                };
                                let (markup, color) = match status {
                                    ToolStatus::Running => (LOADER_ICON, theme().primary),
                                    ToolStatus::AwaitingPermission => {
                                        (CIRCLE_ALERT_ICON, theme().destructive)
                                    }
                                    ToolStatus::Denied => {
                                        (CIRCLE_SLASH_ICON, theme().muted_foreground)
                                    }
                                    ToolStatus::Done => {
                                        (CIRCLE_CHECK_ICON, theme().muted_foreground)
                                    }
                                    ToolStatus::Failed => (CIRCLE_X_ICON, theme().destructive),
                                };
                                view()
                                    .text_color(move || color)
                                    .child(stroke_icon(markup, 15.0))
                                    .into_element()
                            })),
                    )
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex_row()
                            .items_center()
                            .gap(px(5.0))
                            .child(
                                text(move || match data.get() {
                                    ItemData::Tool(tool) => {
                                        tool_row_label(&tool.name, &tool.input, tool.status)
                                    }
                                    _ => String::new(),
                                })
                                .flex_shrink(1.0)
                                .truncate()
                                .text_size(px(13.0))
                                .text_color(move || match data.get() {
                                    ItemData::Tool(tool) => tool_row_color(tool.status),
                                    _ => theme().muted_foreground,
                                }),
                            )
                            .child(disclosure_chevron(open)),
                    ),
            ),
    )
}

fn tool_image_view(store: Store, tool_image: crate::agent::events::ToolImage) -> impl IntoElement {
    let src = tool_image.data_uri();
    let src_for_press = src.clone();
    let label = tr("View tool image", "查看工具图片");
    let label_for_a11y = label.clone();
    button()
        .test_id("tool-image")
        .accessibility_label(move || Some(SharedString::from(label_for_a11y.clone())))
        .flex_none()
        .w(px(280.0))
        .h(px(200.0))
        .rounded(px(8.0))
        .overflow_hidden()
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().muted)
        .cursor_pointer()
        .hover(|s| s.opacity(0.9))
        .active(|s| s.opacity(0.75))
        .on_press(move || {
            store.open_image_preview(src_for_press.clone(), tr("Tool image", "工具图片"));
        })
        .child(
            image(src)
                .w_full()
                .h_full()
                .object_fit(ResizeMode::Contain)
                .accessible(true)
                .label(label),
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

fn tool_input_detail(input: &serde_json::Value) -> String {
    let pretty = serde_json::to_string_pretty(input).unwrap_or_default();
    clip_text(&pretty, 4000)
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tool_rows_use_verb_phrases_across_providers() {
        assert_eq!(
            tool_row_label("Bash", &json!({"command": "pnpm --version"}), ToolStatus::Done),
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
            tool_row_label("Read", &json!({"file_path": "src/lib.rs"}), ToolStatus::Done),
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
            tool_row_label("apply_patch", &json!({"file_path": "a.rs"}), ToolStatus::Done),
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
        assert_eq!(thought_duration_label(0), "Thought for <1s");
        assert_eq!(thought_duration_label(4_600), "Thought for 5s");
    }
}
