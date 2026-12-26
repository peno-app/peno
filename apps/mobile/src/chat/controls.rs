use super::*;
use crate::ui::{ICON_CHECK, ICON_SHIELD_CHECK};
use std::rc::Rc;

const ICON_MODEL: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="4" width="16" height="16" rx="3"/><rect x="8.5" y="8.5" width="7" height="7" rx="1.5"/><path d="M9 2v2M15 2v2M9 20v2M15 20v2M2 9h2M2 15h2M20 9h2M20 15h2"/></svg>"#;
const ICON_BRAIN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 5a3 3 0 1 0-5.997.125 4 4 0 0 0-2.526 5.77 4 4 0 0 0 .556 6.588A4 4 0 1 0 12 18Z"/><path d="M12 5a3 3 0 1 1 5.997.125 4 4 0 0 1 2.526 5.77 4 4 0 0 1-.556 6.588A4 4 0 1 1 12 18Z"/><path d="M12 5v13"/></svg>"#;

impl Chat {
    pub(super) fn controls_panel(self) -> impl IntoElement {
        view().w_full().px(px(16.)).pt(px(8.)).child(
            view()
                .w_full()
                .rounded(px(18.))
                .bg(PANEL)
                .border_1()
                .border_color(MUTED.opacity(0.12))
                .p(px(10.))
                .gap(px(10.))
                .child(when(
                    move || self.controls.with(|c| !c.models.is_empty()),
                    move || {
                        let menu_open = signal(false);
                        choice_menu(
                            "chat-model-menu",
                            tr("Model", "模型"),
                            move || {
                                self.controls.with(|c| {
                                    c.model
                                        .as_ref()
                                        .map(|model| model.name.clone())
                                        .unwrap_or_default()
                                })
                            },
                            self.picker_trigger(
                                "chat-model-trigger",
                                tr("Model", "模型").to_owned(),
                                ICON_MODEL,
                                move || {
                                    self.controls.with(|c| {
                                        c.model
                                            .as_ref()
                                            .map(|model| model.name.clone())
                                            .unwrap_or_default()
                                    })
                                },
                            ),
                            None,
                            menu_open,
                            view().w_full().flex_col().child(each(
                                move || self.controls.with(|c| c.models.clone()),
                                |model: &ModelOption| model_value(model),
                                move |model: ReadSignal<ModelOption>, _| {
                                    let initial = model.get_untracked();
                                    choice_item(
                                        format!("chat-model-{}", initial.id),
                                        move || Some(model.get().id) == selected_model_id(self),
                                        move || model.get().name,
                                        None,
                                        None,
                                        move || {
                                            let chosen = model.get_untracked();
                                            self.set_model(chosen);
                                        },
                                    )
                                },
                            )),
                        )
                    },
                ))
                .child(when(
                    move || {
                        self.controls
                            .with(|c| c.allow_default_effort || !c.effort_options.is_empty())
                    },
                    move || {
                        let menu_open = signal(false);
                        let effort_label_now = move || {
                            self.controls.with(|c| match &c.effort {
                                Some(id) => c
                                    .effort_options
                                    .iter()
                                    .find(|option| option.id == *id)
                                    .map(|option| effort_display_name(&option.id, &option.name))
                                    .unwrap_or_else(|| effort_display_name(id, id)),
                                None => tr("Default", "默认").to_owned(),
                            })
                        };
                        choice_menu(
                            "chat-effort-menu",
                            tr("Reasoning effort", "思考强度"),
                            effort_label_now,
                            self.picker_trigger(
                                "chat-effort-trigger",
                                tr("Reasoning effort", "思考强度").to_owned(),
                                ICON_BRAIN,
                                effort_label_now,
                            ),
                            None,
                            menu_open,
                            view()
                                .w_full()
                                .flex_col()
                                .child(when(
                                    move || self.controls.with(|c| c.allow_default_effort),
                                    move || {
                                        choice_item(
                                            "chat-effort-default".to_owned(),
                                            move || self.controls.with(|c| c.effort.is_none()),
                                            || tr("Default", "默认").to_owned(),
                                            Some(Box::new(|| {
                                                tr(
                                                    "Uses the model's built-in reasoning level",
                                                    "使用模型默认的思考深度",
                                                )
                                                .to_owned()
                                            })
                                                as Box<dyn Fn() -> String>),
                                            None,
                                            move || self.set_effort(None),
                                        )
                                    },
                                ))
                                .child(each(
                                    move || self.controls.with(|c| c.effort_options.clone()),
                                    |option: &probe::app::EffortOption| option.id.clone(),
                                    move |option, _| {
                                        let id = option.get_untracked().id;
                                        choice_item(
                                            format!("chat-effort-{id}"),
                                            move || {
                                                let key = option.get().id;
                                                self.controls.with(|c| {
                                                    c.effort.as_deref() == Some(key.as_str())
                                                })
                                            },
                                            move || {
                                                let option = option.get();
                                                effort_display_name(&option.id, &option.name)
                                            },
                                            effort_hint_for(&id).map(|hint| {
                                                Box::new(hint) as Box<dyn Fn() -> String>
                                            }),
                                            None,
                                            move || {
                                                let next = option.get_untracked().id;
                                                self.set_effort(Some(next));
                                            },
                                        )
                                    },
                                )),
                        )
                    },
                ))
                .child(when(
                    move || self.controls.with(|c| !c.permission_modes.is_empty()),
                    move || {
                        let menu_open = signal(false);
                        choice_menu(
                            "chat-permission-menu",
                            tr("Permissions", "权限模式"),
                            move || {
                                permission_label(&self.controls.with(|c| c.permission_mode.clone()))
                            },
                            self.picker_trigger(
                                "chat-permission-trigger",
                                tr("Permissions", "权限模式").to_owned(),
                                ICON_SHIELD_CHECK,
                                move || {
                                    permission_label(
                                        &self.controls.with(|c| c.permission_mode.clone()),
                                    )
                                },
                            ),
                            Some(tr(
                                "Controls how the agent asks before taking actions",
                                "控制智能体执行操作前的审批方式",
                            )),
                            menu_open,
                            view().w_full().flex_col().child(each(
                                move || self.controls.with(|c| c.permission_modes.clone()),
                                |mode| mode.clone(),
                                move |mode, _| {
                                    let value = mode.get_untracked();
                                    let value_desc = value.clone();
                                    choice_item(
                                        format!("chat-permission-{value}"),
                                        move || {
                                            self.controls.with(|c| c.permission_mode == mode.get())
                                        },
                                        move || permission_label(&mode.get()),
                                        {
                                            let fallback = permission_description(&value_desc);
                                            (!fallback.is_empty()).then(|| {
                                                Box::new(move || {
                                                    permission_description(&value_desc)
                                                })
                                                    as Box<dyn Fn() -> String>
                                            })
                                        },
                                        None,
                                        move || self.set_permission_mode(mode.get_untracked()),
                                    )
                                },
                            )),
                        )
                    },
                )),
        )
    }

    fn picker_trigger(
        self,
        id: &'static str,
        label: String,
        glyph: &'static str,
        value: impl Fn() -> String + 'static,
    ) -> impl IntoElement {
        let value_for_a11y = Rc::new(value);
        let value_for_text = value_for_a11y.clone();
        button()
            .test_id(id)
            .accessibility_label(label.clone())
            .w_full()
            .min_h(px(56.))
            .px(px(10.))
            .py(px(8.))
            .rounded(px(14.))
            .flex_row()
            .items_center()
            .gap(px(12.))
            .bg(PAPER.opacity(0.72))
            .border_1()
            .border_color(MUTED.opacity(0.14))
            .transition_colors()
            .duration(120.)
            .ease_out()
            .hover(|s| s.bg(PAPER).border_color(MUTED.opacity(0.24)))
            .active(|s| s.bg(ACCENT_TINT.opacity(0.6)))
            .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
            .disabled(move || self.pending.get())
            .disabled_style(|s| s.opacity(0.5))
            .child(
                view()
                    .w(px(36.))
                    .h(px(36.))
                    .flex_none()
                    .rounded(px(11.))
                    .bg(ACCENT_TINT)
                    .items_center()
                    .justify_center()
                    .child(icon(glyph, 19.0, BLUE)),
            )
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.))
                    .flex_col()
                    .gap(px(2.))
                    .items_start()
                    .child(text(move || label.clone()).text_xs().text_color(MUTED))
                    .child(
                        text(move || (value_for_text)())
                            .w_full()
                            .text_size(px(15.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(INK)
                            .truncate(),
                    ),
            )
            .child(
                view()
                    .w(px(28.))
                    .h(px(28.))
                    .flex_none()
                    .rounded_full()
                    .bg(MUTED.opacity(0.09))
                    .items_center()
                    .justify_center()
                    .child(icon(ICON_CHEVRON_DOWN, 15.0, MUTED)),
            )
    }

    pub(super) fn more_menu(self) -> impl IntoElement {
        menu()
            .presentation(MenuPresentation::Sheet)
            .backdrop_style(|s| s.bg(INK.opacity(0.32)))
            .popup_style(|s| {
                s.pt(px(8.))
                    .pl_safe_area_plus(px(8.))
                    .pr_safe_area_plus(px(8.))
                    .pb_safe_area_plus(px(8.))
                    .rounded_t(px(24.))
                    .bg(PANEL)
                    .flex_col()
                    .gap(px(2.))
            })
            .trigger(
                button()
                    .test_id("chat-more")
                    .w(px(44.))
                    .h(px(44.))
                    .rounded_full()
                    .items_center()
                    .justify_center()
                    .active(|s| s.opacity(0.6))
                    .accessibility_label(move || Some(SharedString::from(tr("More", "更多"))))
                    .child(icon(ICON_MORE, 22.0, MUTED)),
            )
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(2.))
                    .child(self.menu_action(
                        "chat-rename",
                        move || tr("Rename", "重命名"),
                        false,
                        move || self.rename(),
                    ))
                    .child(self.menu_action(
                        "chat-pin",
                        move || {
                            if self.current.get().is_some_and(|s| s.pinned) {
                                tr("Unpin", "取消置顶")
                            } else {
                                tr("Pin", "置顶")
                            }
                        },
                        false,
                        move || self.pin_session(),
                    ))
                    .child(self.menu_action(
                        "chat-archive",
                        move || tr("Archive", "归档"),
                        false,
                        move || self.archive_session(),
                    ))
                    .child(
                        menu_separator()
                            .w_full()
                            .h(px(1.))
                            .my(px(4.))
                            .bg(MUTED.opacity(0.10)),
                    )
                    .child(self.menu_action(
                        "chat-delete",
                        move || tr("Delete", "删除"),
                        true,
                        move || self.delete_session(),
                    )),
            )
    }

    fn menu_action(
        self,
        id: &'static str,
        label: impl Fn() -> &'static str + 'static,
        destructive: bool,
        press: impl Fn() + 'static,
    ) -> impl IntoElement {
        menu_item()
            .test_id(id)
            .disabled(move || self.pending.get())
            .destructive(destructive)
            .on_select(press)
            .w_full()
            .h(px(48.))
            .flex_row()
            .items_center()
            .px(px(12.))
            .rounded(px(12.))
            .hover(|s| s.bg(MUTED.opacity(0.08)))
            .active(|s| s.opacity(0.65))
            .child(
                text(label)
                    .text_size(px(15.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if destructive { RED } else { INK }),
            )
    }

    pub(super) fn session_sheet(self) -> impl IntoElement {
        view()
            .w_full()
            .bg(PAPER)
            .rounded_t(px(28.))
            .pl_safe_area()
            .pr_safe_area()
            .pb_safe_area_plus(px(4.))
            .gap(px(2.))
            .child(
                view()
                    .w_full()
                    .items_center()
                    .pt(px(10.))
                    .accessibility_elements_hidden(true)
                    .child(
                        view()
                            .w(px(36.))
                            .h(px(5.))
                            .rounded_full()
                            .bg(MUTED.opacity(0.28)),
                    ),
            )
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .px(px(20.))
                    .pt(px(8.))
                    .pb(px(4.))
                    .child(
                        text(|| tr("Session controls", "会话控制"))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(17.))
                            .text_color(INK),
                    )
                    .child(
                        button()
                            .test_id("chat-sheet-done")
                            .h(px(44.))
                            .px(px(8.))
                            .items_center()
                            .justify_center()
                            .active(|s| s.opacity(0.65))
                            .on_press(move || self.sheet_open.set(false))
                            .child(
                                text(|| tr("Done", "完成"))
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(BLUE),
                            ),
                    ),
            )
            .child(when(
                move || {
                    self.capabilities.with(|c| c.controls)
                        && self.controls.with(|c| {
                            !c.models.is_empty()
                                || c.allow_default_effort
                                || !c.effort_options.is_empty()
                                || !c.permission_modes.is_empty()
                        })
                },
                move || self.controls_panel(),
            ))
    }
}

fn selected_model_id(chat: Chat) -> Option<String> {
    chat.controls
        .with(|c| c.model.as_ref().map(|m| m.id.clone()))
}

fn model_value(model: &ModelOption) -> String {
    format!(
        "{}:{}",
        model.id,
        model.provider.clone().unwrap_or_default()
    )
}

fn effort_display_name(id: &str, fallback: &str) -> String {
    peno_chat_presentation::effort_label(id, Some(fallback), crate::i18n::chinese())
}

fn effort_hint_for(id: &str) -> Option<fn() -> String> {
    match id {
        "off" | "none" | "disabled" => Some(|| {
            tr(
                "Fastest response without extra reasoning",
                "不开启额外推理，响应最快",
            )
            .to_owned()
        }),
        "minimal" => {
            Some(|| tr("Light reasoning for simple tasks", "轻度推理，适合简单任务").to_owned())
        }
        "low" => Some(|| {
            tr(
                "Balanced speed for straightforward work",
                "轻度思考，兼顾响应速度",
            )
            .to_owned()
        }),
        "medium" => Some(|| tr("Balanced depth and latency", "均衡思考深度与响应速度").to_owned()),
        "high" => Some(|| {
            tr(
                "Deeper reasoning for complex tasks",
                "更深入推理，适合复杂任务",
            )
            .to_owned()
        }),
        "xhigh" | "max" | "ultra" => Some(|| {
            tr(
                "Maximum reasoning depth, slower responses",
                "最深思考强度，响应时间更长",
            )
            .to_owned()
        }),
        _ => None,
    }
}

fn permission_label(mode: &str) -> String {
    peno_chat_presentation::permission_mode_label(mode, crate::i18n::chinese())
}

fn permission_description(mode: &str) -> String {
    match mode {
        "ask" => tr("You approve actions when needed", "操作按需由你审批").to_owned(),
        "accept-edits" => tr(
            "File edits are allowed directly; other actions need approval",
            "文件编辑直接允许，其他操作按需审批",
        )
        .to_owned(),
        "auto" => tr(
            "The agent reviews actions automatically; you confirm when needed",
            "由智能体自动审批操作，必要时由你确认",
        )
        .to_owned(),
        "full-access" => tr(
            "Allows files outside workspace and network commands without asking",
            "直接允许工作区外文件访问和联网命令",
        )
        .to_owned(),
        _ => String::new(),
    }
}

fn choice_item(
    test_id: String,
    selected: impl Fn() -> bool + 'static,
    title: impl Fn() -> String + 'static,
    description: Option<Box<dyn Fn() -> String>>,
    badge: Option<String>,
    on_choose: impl Fn() + 'static,
) -> AnyElement {
    let selected = Rc::new(selected);
    let title = Rc::new(title);
    let selected_for_bg = selected.clone();
    let selected_for_badge_bg = selected.clone();
    let selected_for_icon = selected.clone();
    let selected_for_a11y = selected.clone();
    let title_for_text = title.clone();
    let title_for_a11y = title.clone();
    let dangerous = test_id == "chat-permission-full-access";
    let description_text: Option<Rc<dyn Fn() -> String>> =
        description.map(|d| Rc::new(d) as Rc<dyn Fn() -> String>);

    let mut content = view().flex_1().min_w(px(0.)).flex_col().gap(px(3.)).child(
        view()
            .w_full()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .child(
                text(move || (title_for_text)())
                    .min_w(px(0.))
                    .flex_shrink(1.0)
                    .text_size(px(15.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || if dangerous { RED } else { INK })
                    .truncate(),
            )
            .child(when(
                {
                    let has_badge = badge.is_some();
                    move || has_badge
                },
                {
                    let badge = badge.clone().unwrap_or_default();
                    move || {
                        view()
                            .flex_none()
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(px(5.))
                            .bg(MUTED.opacity(0.12))
                            .child(text(badge.clone()).text_size(px(11.)).text_color(MUTED))
                    }
                },
            )),
    );
    if let Some(desc) = description_text {
        content = content.child(text(move || desc()).text_size(px(12.)).text_color(MUTED));
    }

    menu_item()
        .test_id(&test_id)
        .role(AccessibilityRole::MenuItemRadio)
        .checked(move || selected_for_a11y())
        .accessibility_label(move || Some(SharedString::from(title_for_a11y())))
        .on_select(on_choose)
        .w_full()
        .min_h(px(58.))
        .px(px(12.))
        .py(px(11.))
        .rounded(px(14.))
        .flex_row()
        .items_center()
        .gap(px(12.))
        .transition_colors()
        .duration(120.)
        .ease_out()
        .bg(move || {
            if selected_for_bg() {
                if dangerous {
                    RED.opacity(0.09)
                } else {
                    ACCENT_TINT.opacity(0.72)
                }
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.bg(MUTED.opacity(0.07)))
        .active(|s| s.bg(MUTED.opacity(0.12)))
        .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
        .child(content)
        .child(
            view()
                .w(px(22.))
                .h(px(22.))
                .flex_none()
                .rounded_full()
                .border_1()
                .border_color(move || {
                    if selected_for_badge_bg() {
                        if dangerous { RED } else { BLUE }
                    } else {
                        MUTED.opacity(0.35)
                    }
                })
                .bg(move || {
                    if selected_for_icon() {
                        if dangerous { RED } else { BLUE }
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .items_center()
                .justify_center()
                .child(when(
                    {
                        let selected_mark = selected.clone();
                        move || selected_mark()
                    },
                    move || icon(ICON_CHECK, 13.0, PAPER),
                )),
        )
        .into_element()
}

fn choice_menu(
    id: &'static str,
    title: &'static str,
    current: impl Fn() -> String + 'static,
    trigger: impl IntoElement,
    subtitle: Option<&'static str>,
    open: Signal<bool>,
    items: impl IntoElement,
) -> impl IntoElement {
    let current = Rc::new(current);
    menu()
        .test_id(id)
        .open(move || Some(open.get()))
        .on_open_change(move |event: &nsh_base::MenuEvent| {
            if let nsh_base::MenuEvent::OpenChange(next, _) = event {
                open.set(*next);
            }
        })
        .presentation(MenuPresentation::Sheet)
        .backdrop_style(|s| s.bg(INK.opacity(0.38)))
        .popup_style(|s| {
            s.pt(px(0.))
                .pb_safe_area_plus(px(10.))
                .rounded_t(px(28.))
                .bg(PANEL)
        })
        .grabber(true)
        .grabber_style(|s| s.w_full().items_center().pt(px(10.)).pb(px(4.)))
        .grabber_content(
            view()
                .w(px(36.))
                .h(px(5.))
                .rounded_full()
                .bg(MUTED.opacity(0.26)),
        )
        .trigger(trigger)
        .child(
            view()
                .w_full()
                .flex_col()
                .child(
                    view()
                        .w_full()
                        .px(px(20.))
                        .pt(px(6.))
                        .pb(px(12.))
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .child(
                                    text(title)
                                        .role(AccessibilityRole::Header)
                                        .text_size(px(18.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(INK),
                                )
                                .child(
                                    button()
                                        .test_id(&format!("{id}-close"))
                                        .accessibility_label(tr("Close", "关闭"))
                                        .w(px(32.))
                                        .h(px(32.))
                                        .rounded_full()
                                        .bg(MUTED.opacity(0.10))
                                        .active(|s| s.opacity(0.65))
                                        .items_center()
                                        .justify_center()
                                        .on_press(move || open.set(false))
                                        .child(icon(ICON_CLOSE, 15.0, MUTED)),
                                ),
                        )
                        .child(when(
                            {
                                let current_outer = current.clone();
                                move || subtitle.is_some() || !current_outer().is_empty()
                            },
                            {
                                let current_block = current.clone();
                                move || {
                                    view()
                                        .w_full()
                                        .flex_col()
                                        .gap(px(3.))
                                        .child(when(
                                            move || subtitle.is_some(),
                                            move || {
                                                text(subtitle.unwrap_or(""))
                                                    .text_size(px(12.5))
                                                    .text_color(MUTED)
                                            },
                                        ))
                                        .child(when(
                                            {
                                                let current_inner = current_block.clone();
                                                move || !current_inner().is_empty()
                                            },
                                            {
                                                let current_text = current_block.clone();
                                                move || {
                                                    text(format!(
                                                        "{}: {}",
                                                        tr("Current", "当前"),
                                                        current_text()
                                                    ))
                                                    .text_size(px(12.5))
                                                    .text_color(BLUE)
                                                }
                                            },
                                        ))
                                }
                            },
                        )),
                )
                .child(view().w_full().px(px(8.)).pb(px(6.)).child(items)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::EngineConfig;
    use nsh_testing::Headless;

    thread_local! {
        static TEST_CHAT: std::cell::RefCell<Option<Chat>> = const { std::cell::RefCell::new(None) };
    }

    #[component]
    fn ControlsFixture() -> impl IntoElement {
        let chat = Chat::new(signal(vec![Route::Home]));
        TEST_CHAT.with(|slot| *slot.borrow_mut() = Some(chat));
        chat.phase.set(Phase::Online);
        chat.capabilities.update(|c| c.controls = true);
        chat.current.set(Some(Session {
            id: 7,
            title: "Demo".into(),
            agent: "Claude".into(),
            agent_id: Some("claude".into()),
            last_message: None,
            status: Status::Idle,
            writable: true,
            pinned: false,
            updated_at_ms: None,
        }));
        chat.controls.set(SessionControls {
            model: Some(ModelOption {
                id: "sonnet".into(),
                name: "Claude Sonnet".into(),
                provider: None,
            }),
            models: vec![
                ModelOption {
                    id: "sonnet".into(),
                    name: "Claude Sonnet".into(),
                    provider: None,
                },
                ModelOption {
                    id: "opus".into(),
                    name: "Claude Opus".into(),
                    provider: None,
                },
            ],
            effort: Some("high".into()),
            effort_options: vec![
                probe::app::EffortOption {
                    id: "low".into(),
                    name: "Low".into(),
                },
                probe::app::EffortOption {
                    id: "high".into(),
                    name: "High".into(),
                },
            ],
            allow_default_effort: true,
            permission_mode: "ask".into(),
            permission_modes: vec![
                "ask".into(),
                "accept-edits".into(),
                "auto".into(),
                "full-access".into(),
            ],
        });
        let (tx, mut rx) = mpsc::channel(1);
        chat.commands.replace(Some(tx));
        spawn(async move {
            while let Some(command) = rx.recv().await {
                if let Command::SetPermissionMode { session: 7, mode } = command {
                    chat.controls.update(|c| c.permission_mode = mode);
                }
                chat.pending.set(false);
            }
        });
        chat.sheet_open.set(true);
        view().flex_1().child(chat.conversation())
    }

    #[test]
    fn permission_and_effort_labels_match_desktop_labels() {
        // Both permission_label and effort_display_name delegate to the same shared
        // mapping used by desktop's labels.rs (locale read requires the engine thread).
        for (mode, en, zh) in [
            ("ask", "Default permissions", "默认权限"),
            ("accept-edits", "Auto accept edits", "允许编辑"),
            ("auto", "Auto-review", "自动审批"),
            ("full-access", "Full access", "完全访问"),
        ] {
            assert_eq!(
                peno_chat_presentation::permission_mode_label(mode, false),
                en
            );
            assert_eq!(
                peno_chat_presentation::permission_mode_label(mode, true),
                zh
            );
        }
        assert_eq!(
            peno_chat_presentation::permission_mode_label("custom-mode", false),
            "custom-mode"
        );
        assert_eq!(
            peno_chat_presentation::effort_label("persistent", None, false),
            "Persistent"
        );
        assert_eq!(
            peno_chat_presentation::effort_label("xhigh", Some("Ignored"), false),
            "Extra high"
        );
        assert_eq!(
            peno_chat_presentation::effort_label("custom", Some("Custom label"), false),
            "Custom label"
        );
    }

    #[test]
    fn permission_changes_keep_the_draft_and_confirm_full_access() -> Result<(), String> {
        use nsh_testing::DialogAnswer;

        let mut config = EngineConfig::new(nsh_testing::windowed_root::<ControlsFixture>());
        config.environment.reduce_motion = true;
        config.viewport = Size::new(px(390.), px(844.));
        let mut app = Headless::start(config).map_err(|e| e.to_string())?;
        let notice = "id:chat-permission-notice";
        app.wait_for("id:chat-sheet-done")?;
        app.press("id:chat-sheet-done")?;
        app.wait_for("id:chat-input")?;
        app.type_text("id:chat-input", "keep this draft")?;
        assert!(!app.screen().matches(notice)?);

        for (mode, warning) in [
            ("accept-edits", "Auto accept edits:"),
            ("auto", "Auto-review:"),
            ("full-access", "Full access:"),
            ("ask", ""),
        ] {
            app.press("id:chat-controls")?;
            app.press("id:chat-permission-trigger")?;
            if mode == "full-access" {
                app.on_dialog(|_| DialogAnswer::Press("Cancel".into()));
                app.press("id:chat-permission-full-access")?;
                app.wait_for_gone("id:chat-permission-full-access", Duration::from_secs(2))?;
                assert_eq!(app.screen().dialogs().len(), 1);
                app.press("id:chat-permission-trigger")?;
                app.wait_for("id:chat-permission-auto")?;
                assert_eq!(
                    app.screen()
                        .accessibility_state("id:chat-permission-auto")?
                        .checked,
                    Some(nsh_core::Checked::True)
                );
                app.on_dialog(|_| DialogAnswer::Press("Enable Full access".into()));
            }
            let option = format!("id:chat-permission-{mode}");
            app.press(&option)?;
            app.wait_for_gone(&option, Duration::from_secs(2))?;
            app.press("id:chat-sheet-done")?;
            if warning.is_empty() {
                app.wait_for_gone(notice, Duration::from_secs(2))?;
            } else {
                app.wait_for(&format!("text:/{warning}/"))?;
                assert!(app.screen().matches(notice)?);
            }
            assert_eq!(
                app.screen().input_text("id:chat-input")?,
                Some("keep this draft")
            );
            assert!(app.screen().enabled("id:chat-send")?);
        }
        assert_eq!(app.screen().dialogs().len(), 2);
        Ok(())
    }

    #[test]
    fn session_control_secondary_sheets_open_and_dismiss_cleanly() {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<ControlsFixture>());
        config.environment.locale = nsh_core::platform::Locale::parse("zh-CN").unwrap();
        config.environment.locale_settings.languages =
            nsh_core::platform::Languages::one(config.environment.locale);
        let mut app = Headless::start(config).unwrap();
        app.wait_for("id:chat-model-trigger").unwrap();

        app.press("id:chat-model-trigger").unwrap();
        app.wait_for("id:chat-model-opus").unwrap();
        assert_eq!(app.screen().count("id:chat-model-opus").unwrap(), 1);
        app.press("id:chat-model-opus").unwrap();
        app.wait(Duration::from_millis(350)).unwrap();
        assert_eq!(app.screen().count("id:chat-model-opus").unwrap(), 0);

        app.press("id:chat-effort-trigger").unwrap();
        app.wait_for("id:chat-effort-low").unwrap();
        assert!(app.shows("低"));
        app.press("id:chat-effort-default").unwrap();
        app.wait(Duration::from_millis(350)).unwrap();
        assert_eq!(app.screen().count("id:chat-effort-low").unwrap(), 0);

        app.press("id:chat-permission-trigger").unwrap();
        app.wait_for("id:chat-permission-full-access").unwrap();
        assert!(app.shows("文件编辑直接允许，其他操作按需审批"));
        app.press("id:chat-permission-menu-close").unwrap();
        app.wait(Duration::from_millis(350)).unwrap();
        assert_eq!(
            app.screen()
                .count("id:chat-permission-full-access")
                .unwrap(),
            0
        );
    }
}
