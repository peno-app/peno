//! Tool call rows: labels, status glyphs, expanded input/output and images.

use super::*;
use crate::ui::theme as ui_theme;

pub(super) fn tool_row_label(name: &str, input: &serde_json::Value, status: ToolStatus) -> String {
    let action = crate::state::tool_action_text(name, input);
    // The local header can fall back to a JSON preview; never send it to the phone.
    let action = if action.is_empty() {
        crate::state::tool_input_summary(name, input).into()
    } else {
        action
    };
    crate::i18n::process_labels().tool(name, &action, status.into())
}

fn tool_row_color(status: ToolStatus) -> AdaptiveColor {
    match status {
        ToolStatus::Failed | ToolStatus::AwaitingPermission => theme().destructive,
        ToolStatus::Running => theme().foreground,
        ToolStatus::Done => theme().foreground.opacity(0.88),
        ToolStatus::Denied | ToolStatus::Interrupted => theme().muted_foreground,
    }
}

const TOOL_SEARCH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>"#;
const TOOL_READ_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/></svg>"#;
const TOOL_EDIT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z"/><path d="m15 5 4 4"/></svg>"#;
const TOOL_RUN_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polyline points="4 17 10 11 4 5"/><line x1="12" x2="20" y1="19" y2="19"/></svg>"#;
const TOOL_CHECK_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m5 12 4.5 4.5L19 7"/></svg>"#;

pub(super) fn tool_kind_icon(name: &str) -> &'static str {
    use peno_chat_presentation::ToolAction;
    match peno_chat_presentation::tool_action(name) {
        ToolAction::Run => TOOL_RUN_ICON,
        ToolAction::Read | ToolAction::Write => TOOL_READ_ICON,
        ToolAction::Edit => TOOL_EDIT_ICON,
        ToolAction::Search | ToolAction::Fetch => TOOL_SEARCH_ICON,
        _ => TOOL_READ_ICON,
    }
}

/// Bound tool detail blocks so an unexpectedly huge payload (for example an
/// inline data URI a provider forgot to extract) cannot stretch the timeline.
const TOOL_OUTPUT_MAX_HEIGHT: f32 = 280.0;
const TOOL_INPUT_MAX_HEIGHT: f32 = 200.0;

fn tool_has_input(input: &serde_json::Value) -> bool {
    match input {
        serde_json::Value::Null => false,
        serde_json::Value::Object(map) => !map.is_empty(),
        serde_json::Value::Array(items) => !items.is_empty(),
        serde_json::Value::String(text) => !text.trim().is_empty(),
        _ => true,
    }
}

pub(super) fn tool_expanded_content(slot: ItemSlot, store: Store) -> impl IntoElement {
    let data = slot.data;
    view()
        .w_full()
        .test_id("tool-detail")
        .pl(px(BODY_INSET))
        .pb(px(8.0))
        .pt(px(2.0))
        .pr(px(4.0))
        .child(
            view()
                .w_full()
                .flex_col()
                .gap(px(8.0))
                .child(when(
                    move || {
                        data.with(|item| match item {
                            ItemData::Tool(tool) => {
                                tool.result.is_some() || tool_has_input(&tool.input)
                            }
                            _ => false,
                        })
                    },
                    move || {
                        view()
                            .w_full()
                            .rounded_xl()
                            .bg(ui_theme::code_bg)
                            .px_5()
                            .py_4()
                            .flex_col()
                            .gap(px(8.0))
                            .child(when(
                                move || {
                                    data.with(|item| match item {
                                        ItemData::Tool(tool) => tool.result.is_some(),
                                        _ => false,
                                    })
                                },
                                move || {
                                    view()
                                        .w_full()
                                        .flex_col()
                                        .gap(px(6.0))
                                        .child(
                                            scroll()
                                                .w_full()
                                                .max_h(px(TOOL_OUTPUT_MAX_HEIGHT))
                                                .child(
                                                    text(move || {
                                                        data.with(|item| match item {
                                                            ItemData::Tool(tool) => tool
                                                                .result
                                                                .clone()
                                                                .unwrap_or_default(),
                                                            _ => String::new(),
                                                        })
                                                    })
                                                    .w_full()
                                                    .font_family("monospace")
                                                    .text_size(px(13.0))
                                                    .line_height(px(22.0))
                                                    .text_color(ui_theme::code_foreground)
                                                    .select_text(),
                                                ),
                                        )
                                        .child(view().w_full().flex_row().justify_end().child(
                                            copy_action(
                                                "Copy tool output",
                                                "复制工具输出",
                                                move || {
                                                    data.with(|item| match item {
                                                        ItemData::Tool(tool) => {
                                                            tool.result.clone().unwrap_or_default()
                                                        }
                                                        _ => String::new(),
                                                    })
                                                },
                                            ),
                                        ))
                                },
                            ))
                            .child(when(
                                move || {
                                    data.with(|item| match item {
                                        ItemData::Tool(tool) => tool_has_input(&tool.input),
                                        _ => false,
                                    })
                                },
                                move || {
                                    scroll().w_full().max_h(px(TOOL_INPUT_MAX_HEIGHT)).child(
                                        text(move || {
                                            data.with(|item| match item {
                                                ItemData::Tool(tool) => {
                                                    tool_input_detail(&tool.input)
                                                }
                                                _ => String::new(),
                                            })
                                        })
                                        .w_full()
                                        .font_family("monospace")
                                        .text_size(px(13.0))
                                        .line_height(px(20.0))
                                        .text_color(move || {
                                            ui_theme::code_foreground().opacity(0.85)
                                        })
                                        .select_text(),
                                    )
                                },
                            ))
                    },
                ))
                .child(when(
                    move || {
                        data.with(|item| match item {
                            ItemData::Tool(tool) => !tool.images.is_empty(),
                            _ => false,
                        })
                    },
                    move || {
                        view()
                            .w_full()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(each(
                                move || {
                                    data.with(|item| match item {
                                        ItemData::Tool(tool) => tool.images.clone(),
                                        _ => Vec::new(),
                                    })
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

pub(super) fn tool_view(slot: ItemSlot, store: Store) -> impl IntoElement {
    let data = slot.data;
    let open = slot.open;
    let running = computed(move || {
        data.with(|item| matches!(item, ItemData::Tool(tool) if tool.status == ToolStatus::Running))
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
            .reveal(move || !reduce_motion())
            .content(dynamic(move || tool_expanded_content(slot, store)))
            .child(
                RowButton::new(move || {
                    data.with(|item| match item {
                        ItemData::Tool(tool) => format!(
                            "{} {} — {} ({})",
                            tr("Tool", "工具"),
                            tool.name,
                            tool_row_label(&tool.name, &tool.input, tool.status),
                            tool_status_label(tool.status)
                        ),
                        _ => String::new(),
                    })
                })
                .size(ControlSize::Md)
                .test_id(format!("tool-step-{}", slot.key))
                .expanded(move || open.get())
                .on_press(move || open.update(|v| *v = !*v))
                .child(
                    view()
                        .flex_none()
                        .ml(px(-4.0))
                        .size(px(24.0))
                        .mr_6()
                        .rounded_full()
                        .bg(move || theme().background)
                        .text_color(move || theme().muted_foreground)
                        .items_center()
                        .justify_center()
                        .child(dynamic(move || {
                            let markup = data.with_untracked(|item| match item {
                                ItemData::Tool(tool) => tool_kind_icon(&tool.name),
                                _ => TOOL_READ_ICON,
                            });
                            stroke_icon(markup, 15.0).into_element()
                        })),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            text(move || {
                                data.with(|item| match item {
                                    ItemData::Tool(tool) => {
                                        tool_row_label(&tool.name, &tool.input, tool.status)
                                    }
                                    _ => String::new(),
                                })
                            })
                            .flex_shrink(1.0)
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(move || {
                                data.with(|item| match item {
                                    ItemData::Tool(tool) => tool_row_color(tool.status),
                                    _ => theme().muted_foreground,
                                })
                            }),
                        )
                        .child(view().flex_1().min_w(px(4.0)))
                        .child(
                            text(move || {
                                slot.started_at
                                    .zip(slot.finished_at.get())
                                    .map(|(start, end)| {
                                        format!(
                                            "{:.1} s",
                                            end.saturating_duration_since(start).as_secs_f32()
                                        )
                                    })
                                    .unwrap_or_default()
                            })
                            .text_xs()
                            .tabular_nums()
                            .text_color(move || theme().muted_foreground),
                        )
                        .child(
                            view()
                                .flex_none()
                                .w(px(18.0))
                                .h(px(18.0))
                                .items_center()
                                .justify_center()
                                .child(dynamic(move || {
                                    let status = data.with(|item| match item {
                                        ItemData::Tool(tool) => tool.status,
                                        _ => ToolStatus::Done,
                                    });
                                    match status {
                                        ToolStatus::Running => view()
                                            .bind_motion(&spin)
                                            .text_color(crate::ui::theme::brand_accent())
                                            .child(stroke_icon(ui_theme::signal_icon(), 16.0))
                                            .into_element(),
                                        ToolStatus::AwaitingPermission => view()
                                            .text_color(ui_theme::warning_color())
                                            .child(stroke_icon(CIRCLE_ALERT_ICON, 14.0))
                                            .into_element(),
                                        ToolStatus::Failed => view()
                                            .text_color(theme().destructive)
                                            .child(stroke_icon(CIRCLE_X_ICON, 14.0))
                                            .into_element(),
                                        ToolStatus::Done => view()
                                            .text_color(ui_theme::success_color())
                                            .child(stroke_icon(TOOL_CHECK_ICON, 14.0))
                                            .into_element(),
                                        _ => view()
                                            .text_color(theme().muted_foreground)
                                            .child(stroke_icon(CIRCLE_SLASH_ICON, 14.0))
                                            .into_element(),
                                    }
                                })),
                        )
                        .child(disclosure_chevron(open)),
                )
                .into_element(),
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
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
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

fn tool_input_detail(input: &serde_json::Value) -> String {
    serde_json::to_string_pretty(input).unwrap_or_default()
}

fn tool_status_label(status: ToolStatus) -> &'static str {
    crate::i18n::process_labels().tool_status(status.into())
}

#[test]
fn only_the_tool_header_abbreviates_a_long_command() {
    let command = format!("echo {}\nprintf 'two  spaces'", "x".repeat(4_100));
    let input = serde_json::json!({"command": command});
    let header = tool_row_label("Bash", &input, ToolStatus::Done);
    assert!(header.ends_with('…'));
    let detail: serde_json::Value = serde_json::from_str(&tool_input_detail(&input)).unwrap();
    assert_eq!(detail, input);
}
