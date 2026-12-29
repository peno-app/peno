use super::*;

pub(super) fn read_only_card(store: Store, session: SessionModel) -> impl IntoElement {
    view()
        .test_id("composer-read-only")
        .w_full()
        .min_h(px(88.0))
        .mb_10()
        .px_5()
        .py_4()
        .rounded_2xl()
        .bg(crate::ui::theme::surface_subtle)
        .flex_row()
        .items_center()
        .gap_4()
        .child(control_icon(crate::ui::EYE_ICON, 22.0))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap_1()
                .child(
                    text(move || {
                        let name = session.meta.with(|m| m.provider.display_name());
                        if chinese() {
                            format!("{name} 不可用")
                        } else {
                            format!("{name} is unavailable")
                        }
                    })
                    .text_size(px(15.0))
                    .font_weight(FontWeight::MEDIUM),
                )
                .child(
                    text(move || {
                        tr(
                            "You can still read this session. Enable the agent to send a message.",
                            "你仍可阅读此会话。启用智能体后即可发送消息。",
                        )
                    })
                    .text_sm()
                    .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            Button::tr("Open agents…", "打开智能体设置…")
                .test_id("composer-open-agents")
                .size(ControlSize::Lg)
                .tone(ButtonTone::Outline)
                .on_press(move || store.open_settings_at(crate::state::SettingsTab::Agents))
                .into_element(),
        )
}

pub(super) fn permission_bar(store: Store, session: SessionModel) -> impl IntoElement {
    let permission = session.permission;
    let session_id = session.id;
    let selection = signal((String::new(), Vec::new()));
    let workspace = store.active_workspace();
    let is_question = computed(move || {
        permission.with(|pending| {
            pending
                .as_ref()
                .is_some_and(|p| p.kind == PermissionKind::Question)
        })
    });
    view()
        .test_id("permission-bar")
        .role(AccessibilityRole::Alert)
        .label(move || {
            if is_question.get() {
                tr("Agent question", "智能体提问")
            } else {
                tr("Approval required", "需要审批")
            }
        })
        .accessibility_live_region(|| LiveRegion::Assertive)
        .w_full()
        .rounded(px(18.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(crate::ui::theme::accent_line)
        .bg(move || theme().card)
        .p_5()
        .gap_5()
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(
                    view()
                        .flex_none()
                        .size(px(36.0))
                        .rounded_lg()
                        .bg(move || theme().secondary)
                        .text_color(crate::ui::theme::accent_ink)
                        .items_center()
                        .justify_center()
                        .child(control_icon(SHIELD_ICON, 20.0)),
                )
                .child(
                    text(move || {
                        if is_question.get() {
                            return tr("Agent question", "智能体提问");
                        }
                        let agent = session.meta.with(|meta| meta.provider.display_name());
                        let tool = pending_tool(&permission);
                        if peno_chat_presentation::tool_action(&tool)
                            == peno_chat_presentation::ToolAction::Run
                        {
                            if chinese() {
                                format!("允许 {agent} 运行此命令吗？")
                            } else {
                                format!("Allow {agent} to run this command?")
                            }
                        } else if chinese() {
                            format!("允许 {agent} 使用 {tool} 吗？")
                        } else {
                            format!("Allow {agent} to use {tool}?")
                        }
                    })
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(17.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().foreground),
                )
                .child(
                    text(move || {
                        let name = workspace
                            .as_ref()
                            .map(workspace_display_name)
                            .unwrap_or_default();
                        if is_question.get() {
                            let agent = session.meta.with(|meta| meta.provider.display_name());
                            format!("{agent} · {name}")
                        } else {
                            name
                        }
                    })
                    .max_w(relative(0.28))
                    .truncate()
                    .text_size(px(13.0))
                    .text_color(move || theme().muted_foreground),
                ),
        )
        .child(dynamic(move || {
            let Some(pending) = permission.get() else {
                return view().into_element();
            };
            let content = if pending.kind == PermissionKind::Question {
                question_prompt(store, session_id, pending, selection)
            } else {
                approval_prompt(store, session_id, pending)
            };
            view().w_full().child(content).into_element()
        }))
}

fn approval_prompt(store: Store, session_id: u64, pending: PendingPermission) -> AnyElement {
    let action = crate::state::tool_action_text(&pending.tool_name, &pending.input);
    let summary = if action.is_empty() {
        pending.summary
    } else {
        action.into_owned()
    };
    let tool_name = pending.tool_name;
    view()
        .w_full()
        .flex_col()
        .gap(px(12.0))
        .child(
            view()
                .w_full()
                .min_h(px(46.0))
                .px_4()
                .py_3()
                .rounded(move || theme().radius)
                .bg(crate::ui::theme::surface_subtle)
                .flex_row()
                .items_center()
                .gap_3()
                .child(control_icon(TERMINAL_ICON, 17.0))
                .child(
                    text(tool_name)
                        .font_family("monospace")
                        .text_size(px(13.0))
                        .max_w(relative(0.25))
                        .truncate()
                        .text_color(move || theme().muted_foreground),
                )
                .child(
                    scroll().flex_1().max_h(px(100.0)).child(
                        text(summary)
                            .test_id("permission-request-details")
                            .w_full()
                            .font_family("monospace")
                            .text_sm()
                            .line_height(px(21.0))
                            .text_color(move || theme().foreground)
                            .select_text(),
                    ),
                ),
        )
        .child(approval_actions(store, session_id))
        .into_element()
}

fn approval_actions(store: Store, session_id: u64) -> AnyElement {
    view()
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(
            Button::tr("Deny", "拒绝")
                .test_id("permission-deny")
                .size(ControlSize::Lg)
                .tone(ButtonTone::Danger)
                .on_press(move || store.respond_permission(session_id, PermissionDecision::Deny))
                .into_element(),
        )
        .child(view().flex_1())
        .child(
            Button::tr("Allow for session", "本次会话始终允许")
                .test_id("permission-allow-session")
                .accessibility_label(move || tr("Always Allow for Session", "本次会话始终允许"))
                .size(ControlSize::Lg)
                .tone(ButtonTone::Outline)
                .on_press(move || {
                    store.respond_permission(session_id, PermissionDecision::AllowAlways)
                })
                .into_element(),
        )
        .child(
            Button::tr("Allow once", "允许一次")
                .test_id("permission-allow-once")
                .accessibility_label(move || tr("Allow Once", "允许一次"))
                .size(ControlSize::Lg)
                .tone(ButtonTone::Primary)
                .on_press(move || {
                    store.respond_permission(session_id, PermissionDecision::AllowOnce)
                })
                .into_element(),
        )
        .into_element()
}

fn is_reject_choice(option: &PermissionOption) -> bool {
    option.kind.starts_with("reject") || option.kind == "deny"
}

fn question_prompt(
    store: Store,
    session_id: u64,
    pending: PendingPermission,
    selection: Signal<(String, Vec<String>)>,
) -> AnyElement {
    let current_key = format!(
        "{}:{}:{}",
        pending.request_id, pending.question_index, pending.summary
    );
    let has_reject = pending.options.iter().any(is_reject_choice);
    let multi_select = pending.multi_select;

    let mut body = view().w_full().flex_col().gap(px(10.0));
    let header = pending
        .header
        .clone()
        .filter(|header| !header.trim().is_empty());
    let show_progress = pending.question_total > 1;
    if header.is_some() || show_progress {
        let mut meta = view().w_full().flex_row().items_center().gap(px(8.0));
        match header {
            Some(header) => {
                meta = meta.child(
                    text(header)
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().muted_foreground)
                        .truncate(),
                );
            }
            None => {
                meta = meta.child(view().flex_1());
            }
        }
        if show_progress {
            meta = meta.child(
                text(format!(
                    "{} / {}",
                    pending.question_index + 1,
                    pending.question_total
                ))
                .flex_none()
                .px(px(6.0))
                .py(px(1.0))
                .rounded(px(999.0))
                .bg(move || theme().muted)
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().muted_foreground),
            );
        }
        body = body.child(meta);
    }
    body = body.child(
        text(pending.summary.clone())
            .w_full()
            .text_size(px(14.5))
            .font_weight(FontWeight::SEMIBOLD)
            .line_height(px(21.0))
            .text_color(move || theme().foreground),
    );

    let mut rows: Vec<AnyElement> = Vec::new();
    for (index, option) in pending.options.iter().enumerate() {
        let option_id = option.option_id.clone();
        let row = if multi_select {
            let selected_signal = selection;
            let selected_key = current_key.clone();
            let selected_option = option.option_id.clone();
            let is_selected: Rc<dyn Fn() -> bool> = Rc::new(move || {
                selected_signal
                    .with(|(key, values)| key == &selected_key && values.contains(&selected_option))
            });
            let key = current_key.clone();
            question_option_row(index, option, true, is_selected, move || {
                let option_id = option_id.clone();
                let key = key.clone();
                selection.update(|(selected_key, values)| {
                    if selected_key != &key {
                        *selected_key = key.clone();
                        values.clear();
                    }
                    if let Some(position) = values.iter().position(|value| value == &option_id) {
                        values.remove(position);
                    } else {
                        values.push(option_id.clone());
                    }
                });
            })
        } else {
            question_option_row(index, option, false, Rc::new(|| false), move || {
                store.respond_permission(
                    session_id,
                    PermissionDecision::Select(vec![option_id.clone()]),
                );
            })
        };
        rows.push(row);
    }
    body = body.child(
        scroll()
            .w_full()
            .max_h(px(360.0))
            .child(view().w_full().flex_col().gap(px(6.0)).children(rows)),
    );

    if multi_select {
        let key = current_key.clone();
        let disabled_key = key.clone();
        let label_key = key.clone();
        let mut footer = view().w_full().flex_row().items_center().gap(px(8.0));
        if !has_reject {
            footer = footer.child(question_deny_button(store, session_id));
        }
        footer = footer.child(view().flex_1()).child(
            Button::new(move || {
                let count = selection.with(|(selected_key, values)| {
                    if selected_key == &label_key {
                        values.len()
                    } else {
                        0
                    }
                });
                if count > 0 {
                    format!("{} ({count})", tr("Submit", "提交"))
                } else {
                    tr("Submit", "提交").to_owned()
                }
            })
            .size(ControlSize::Lg)
            .tone(ButtonTone::Primary)
            .test_id("permission-choice-submit")
            .disabled(move || {
                selection.with(|(selected_key, values)| {
                    selected_key != &disabled_key || values.is_empty()
                })
            })
            .on_press(move || {
                let values = selection.with(|(selected_key, values)| {
                    if selected_key == &key {
                        values.clone()
                    } else {
                        Vec::new()
                    }
                });
                if !values.is_empty() {
                    store.respond_permission(session_id, PermissionDecision::Select(values));
                    selection.set((String::new(), Vec::new()));
                }
            })
            .into_element()
            .into_element(),
        );
        body = body.child(footer);
    } else if !has_reject {
        body = body.child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(view().flex_1())
                .child(question_deny_button(store, session_id)),
        );
    }
    body.into_element()
}

fn question_deny_button(store: Store, session_id: u64) -> AnyElement {
    Button::tr("Deny", "拒绝")
        .size(ControlSize::Lg)
        .tone(ButtonTone::Danger)
        .test_id("permission-choice-deny")
        .on_press(move || store.respond_permission(session_id, PermissionDecision::Deny))
        .into_element()
        .into_element()
}

fn question_option_row(
    index: usize,
    option: &PermissionOption,
    multi_select: bool,
    selected: Rc<dyn Fn() -> bool>,
    on_press: impl Fn() + 'static,
) -> AnyElement {
    let test_id = format!("permission-choice-{index}");
    let title = option.name.clone();
    let description = option.description.clone();
    let accessibility_label = option.name.clone();

    let selected_bg = selected.clone();
    let selected_border = selected.clone();
    let hovered_selected = selected.clone();
    let hovered_selected_border = selected.clone();
    let indicator_border = selected.clone();
    let indicator_bg = selected.clone();
    let indicator_mark = selected.clone();
    let selected_state = selected;

    let mut indicator = view()
        .flex_none()
        .w(px(18.0))
        .h(px(18.0))
        .rounded(if multi_select { px(5.0) } else { px(9.0) })
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || {
            if indicator_border() {
                theme().primary
            } else {
                theme().input
            }
        })
        .bg(move || {
            if indicator_bg() {
                theme().primary
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .items_center()
        .justify_center();
    if multi_select {
        indicator = indicator.child(
            svg(ImageSrc::svg_markup(CHECK_ICON))
                .flex_none()
                .w(px(12.0))
                .h(px(12.0))
                .text_color(move || theme().primary_foreground)
                .opacity(move || if indicator_mark() { 1.0_f32 } else { 0.0_f32 }),
        );
    } else {
        indicator = indicator.child(
            view()
                .w(px(6.0))
                .h(px(6.0))
                .rounded_full()
                .bg(move || theme().primary_foreground)
                .opacity(move || if indicator_mark() { 1.0_f32 } else { 0.0_f32 }),
        );
    }

    let mut content = view()
        .flex_1()
        .min_w(px(0.0))
        .flex_col()
        .gap(px(2.0))
        .child(
            text(move || title.clone())
                .w_full()
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .line_height(px(18.0))
                .text_color(move || theme().foreground),
        );
    if let Some(description) = description {
        content = content.child(
            text(move || description.clone())
                .w_full()
                .text_size(px(12.0))
                .line_height(px(17.0))
                .text_color(move || theme().muted_foreground),
        );
    }

    button()
        .test_id(&test_id)
        .accessibility_label(move || Some(SharedString::from(accessibility_label.clone())))
        .role(move || {
            if multi_select {
                AccessibilityRole::Checkbox
            } else {
                AccessibilityRole::Radio
            }
        })
        .accessibility_state(move || AccessibilityState {
            checked: Some(if selected_state() {
                Checked::True
            } else {
                Checked::False
            }),
            ..Default::default()
        })
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .px(px(12.0))
        .py(px(10.0))
        .rounded(px(10.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || {
            if selected_border() {
                crate::ui::theme::accent_line()
            } else {
                theme().border
            }
        })
        .bg(move || {
            if selected_bg() {
                theme().secondary
            } else {
                theme().card
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if hovered_selected() {
                    theme().secondary
                } else {
                    theme().muted
                }
            })
            .border_color(move || {
                if hovered_selected_border() {
                    crate::ui::theme::accent_line()
                } else {
                    theme().input
                }
            })
        })
        .transition_colors()
        .duration(move || if reduce_motion() { 0.0_f32 } else { 120.0_f32 })
        .active(|s| s.opacity(0.9))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .on_press(on_press)
        .child(indicator)
        .child(content)
        .into_element()
}

fn pending_tool(permission: &Signal<Option<PendingPermission>>) -> String {
    permission.with(|pending| {
        pending
            .as_ref()
            .map(|pending| pending.tool_name.clone())
            .unwrap_or_default()
    })
}

