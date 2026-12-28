//! Assistant markdown rendering: code blocks, images and streaming caret.

use super::*;

fn markdown_options(streaming: bool) -> MarkdownOptions {
    MarkdownOptions {
        streaming,
        math: false,
        html: false,
        ..MarkdownOptions::default()
    }
}

/// A small caret pulsing at the end of a streaming reply.
pub(super) fn streaming_caret_spec() -> MotionSpec {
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
    if is_unified_patch(language.as_deref(), &code.code) {
        let source = code.code;
        let height = (source.lines().count() as f32 * 24.0).clamp(96.0, 336.0);
        let patch = source.clone();
        return view()
            .w_full()
            .rounded_2xl()
            .border_1()
            .border_color(move || theme().border)
            .bg(crate::ui::theme::surface_subtle)
            .overflow_hidden()
            .child(
                view()
                    .w_full()
                    .min_h(px(44.0))
                    .px_4()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .border_b_1()
                    .border_b_color(move || theme().border)
                    .child(crate::ui::controls::control_icon(
                        crate::ui::composer::FILE_ICON,
                        16.0,
                    ))
                    .child(
                        text(move || tr("Changes", "更改"))
                            .flex_1()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .child(copy_icon_action(
                        "Copy changes",
                        "复制更改",
                        move || source.clone(),
                    )),
            )
            .child(
                nsh_base::diff_view()
                    .patch(patch)
                    .layout(nsh_base::DiffLayout::Unified)
                    .font_size(px(14.0))
                    .line_height(px(24.0))
                    .w_full()
                    .h(px(height)),
            )
            .into_element();
    }
    let language_fallback = language.clone();
    let code_text = code.code.clone();
    let block = CodeBlock::new(language.clone(), code.code);
    let body = nsh_base::text_view()
        .w_full()
        .document(Document::new(vec![Block::CodeBlock(block)]))
        .options(MarkdownOptions {
            math: false,
            html: false,
            ..MarkdownOptions::default()
        })
        .selectable(true)
        .classes(TextViewClasses {
            code_block: Some(SharedString::from("border-0 rounded-none bg-transparent")),
            code_block_scroll: Some(SharedString::from("bg-transparent")),
            ..TextViewClasses::default()
        });
    view()
        .w_full()
        .flex_col()
        .rounded_2xl()
        .border_1()
        .border_color(move || theme().border)
        .bg(crate::ui::theme::surface_subtle)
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
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .font_family("monospace")
                    .text_color(move || theme().muted_foreground),
                )
                .child(copy_action("Copy code", "复制代码", move || {
                    code_text.clone()
                })),
        )
        .child(body)
        .into_element()
}

// Loose +/- examples are common in answers. Keep them as ordinary, copyable
// code unless the native diff viewer has actual file headers and a hunk.
fn is_unified_patch(language: Option<&str>, code: &str) -> bool {
    matches!(language, Some("diff" | "patch"))
        && code.lines().any(|line| line.starts_with("--- "))
        && code.lines().any(|line| line.starts_with("+++ "))
        && code
            .lines()
            .any(|line| line.starts_with("@@ -") && line.contains(" @@"))
}

#[test]
fn only_unified_diffs_use_the_patch_viewer() {
    let patch = "--- a/cache.rs\n+++ b/cache.rs\n@@ -1 +1 @@\n-old\n+new";
    assert!(is_unified_patch(Some("diff"), patch));
    assert!(is_unified_patch(Some("patch"), patch));
    assert!(!is_unified_patch(Some("text"), patch));
    assert!(!is_unified_patch(Some("diff"), "-old\n+new"));
}

pub(super) fn assistant_text(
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
        .text_base()
        .line_height(px(24.0))
        .text_color(move || theme().foreground)
        .gap_3()
        .selectable(true)
        .links(TextViewLinks::Open)
        .render_image(
            move |InContext(image, _): &InContext<TextViewImage, TextViewImageContext>| {
                markdown_image_view(render_workspace.clone(), image.clone())
            },
        )
        .on_image_press(move |image: &TextViewImage| {
            store.open_image_preview(resolve_image_src(&image.src, &workspace), image.alt.clone());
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
                    .bg(crate::ui::theme::brand_accent)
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
            if bytes[index] == b'%'
                && index + 2 < bytes.len()
                && let Ok(hex) = std::str::from_utf8(&bytes[index + 1..index + 3])
                && let Ok(value) = u8::from_str_radix(hex, 16)
            {
                out.push(value);
                index += 3;
                continue;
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
