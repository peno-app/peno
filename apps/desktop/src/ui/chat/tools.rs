//! Tool call rows: labels, status glyphs, expanded input/output and images.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ToolAction {
    Run,
    Read,
    Write,
    Edit,
    Search,
    Fetch,
    Delegate,
    Other,
}

pub(super) fn tool_action(name: &str) -> ToolAction {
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
        if let Some(text) = text
            && !text.trim().is_empty() {
                return Some(text);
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
            ToolStatus::Interrupted => {
                if summary.is_empty() {
                    format!("已中断：{base_zh}")
                } else {
                    format!("已中断：{base_zh} {summary}")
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
            ToolStatus::Interrupted => with_summary(&format!("Interrupted: {base_en}")),
        }
    }
}

pub(super) fn tool_row_label(name: &str, input: &serde_json::Value, status: ToolStatus) -> String {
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
            ToolStatus::Interrupted => format!("{} · {base}", tr("Interrupted", "已中断")),
            _ => base,
        };
    }
    tool_action_label(action, status, &summary)
}

fn tool_row_color(status: ToolStatus) -> AdaptiveColor {
    match status {
        ToolStatus::Failed | ToolStatus::AwaitingPermission => theme().destructive,
        ToolStatus::Running => theme().foreground,
        ToolStatus::Done | ToolStatus::Denied | ToolStatus::Interrupted => {
            theme().muted_foreground
        }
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
                            .rounded(px(10.0))
                            .bg(move || theme().muted)
                            .px(px(12.0))
                            .py(px(10.0))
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
                                            text(move || {
                                                data.with(|item| match item {
                                                    ItemData::Tool(tool) => tool
                                                        .result
                                                        .as_deref()
                                                        .map(|result| clip_text(result, 4000))
                                                        .unwrap_or_default(),
                                                    _ => String::new(),
                                                })
                                            })
                                            .font_family("monospace")
                                            .text_size(px(12.5))
                                            .line_height(px(19.0))
                                            .text_color(move || {
                                                data.with(|item| match item {
                                                    ItemData::Tool(tool) if tool.is_error => {
                                                        theme().destructive
                                                    }
                                                    _ => theme().foreground,
                                                })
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
                                move || {
                                    data.with(|item| match item {
                                        ItemData::Tool(tool) => tool_has_input(&tool.input),
                                        _ => false,
                                    })
                                },
                                move || {
                                    text(move || {
                                        data.with(|item| match item {
                                            ItemData::Tool(tool) => {
                                                tool_input_detail(&tool.input)
                                            }
                                            _ => String::new(),
                                        })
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
        data.with(|item| {
            matches!(item, ItemData::Tool(tool) if tool.status == ToolStatus::Running)
        })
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
            .content(dynamic(move || tool_expanded_content(slot, store)))
            .child(
                button()
                    .expanded(move || Some(open.get()))
                    .accessibility_label(move || {
                        Some(SharedString::from(data.with(|item| match item {
                            ItemData::Tool(tool) => format!(
                                "{} {} — {} ({})",
                                tr("Tool", "工具"),
                                tool.name,
                                tool_row_label(&tool.name, &tool.input, tool.status),
                                tool_status_label(tool.status)
                            ),
                            _ => String::new(),
                        })))
                    })
                    .w_full()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(4.0))
                    .py(px(2.0))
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
                                let status = data.with(|item| match item {
                                    ItemData::Tool(tool) => tool.status,
                                    _ => ToolStatus::Done,
                                });
                                let (markup, color) = match status {
                                    ToolStatus::Running => (LOADER_ICON, theme().primary),
                                    ToolStatus::AwaitingPermission => {
                                        (CIRCLE_ALERT_ICON, theme().destructive)
                                    }
                                    ToolStatus::Denied | ToolStatus::Interrupted => {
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
                                .text_size(px(13.0))
                                .text_color(move || {
                                    data.with(|item| match item {
                                        ItemData::Tool(tool) => tool_row_color(tool.status),
                                        _ => theme().muted_foreground,
                                    })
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
        ToolStatus::Interrupted => tr("Interrupted", "已中断"),
        ToolStatus::Done => tr("Done", "已完成"),
        ToolStatus::Failed => tr("Failed", "失败"),
    }
}
