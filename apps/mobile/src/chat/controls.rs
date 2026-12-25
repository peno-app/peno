use super::*;

impl Chat {
    pub(super) fn controls_panel(self) -> impl IntoElement {
        view().w_full().px(px(16.)).pt(px(10.)).child(
            view()
                .w_full()
                .rounded(px(18.))
                .bg(PANEL)
                .border_1()
                .border_color(MUTED.opacity(0.12))
                .p(px(14.))
                .gap(px(12.))
                .child(when(
                    move || self.controls.with(|c| !c.models.is_empty()),
                    move || {
                        view()
                            .gap(px(6.))
                            .child(label(|| tr("Model", "模型")))
                            .child(
                                select()
                                    .items(move || {
                                        self.controls.with(|c| {
                                            c.models
                                                .iter()
                                                .map(|model| {
                                                    SelectItem::new(
                                                        model_value(model),
                                                        model.name.clone(),
                                                    )
                                                })
                                                .collect::<Vec<_>>()
                                        })
                                    })
                                    .value(move || {
                                        self.controls.with(|c| {
                                            c.model
                                                .as_ref()
                                                .map(|model| SharedString::from(model_value(model)))
                                        })
                                    })
                                    .on_change(move |value: &Option<SharedString>| {
                                        let Some(value) = value else {
                                            return;
                                        };
                                        if let Some(model) = self.controls.with(|c| {
                                            c.models
                                                .iter()
                                                .find(|model| model_value(model) == value.as_str())
                                                .cloned()
                                        }) {
                                            self.set_model(model);
                                        }
                                    })
                                    .disabled(move || self.pending.get())
                                    .accessibility_label(tr("Model", "模型"))
                                    .item_class("rounded-[10px] focus:bg-accent")
                                    .popup_style(picker_popup_style)
                                    .render_item(|entry: &SelectEntry| {
                                        let id = entry
                                            .value
                                            .split(':')
                                            .next()
                                            .unwrap_or_default()
                                            .to_owned();
                                        picker_item(
                                            format!("chat-model-{id}"),
                                            entry.title.to_string(),
                                        )
                                    })
                                    .trigger(picker_trigger("chat-model-trigger", move || {
                                        self.controls.with(|c| {
                                            c.model
                                                .as_ref()
                                                .map(|model| model.name.clone())
                                                .unwrap_or_default()
                                        })
                                    })),
                            )
                    },
                ))
                .child(when(
                    move || {
                        self.controls
                            .with(|c| c.allow_default_effort || !c.effort_options.is_empty())
                    },
                    move || {
                        view()
                            .gap(px(6.))
                            .child(label(|| tr("Reasoning effort", "思考强度")))
                            .child(
                                select()
                                    .items(move || {
                                        self.controls.with(|c| {
                                            let mut items = Vec::new();
                                            if c.allow_default_effort {
                                                items.push(SelectItem::new(
                                                    DEFAULT_EFFORT,
                                                    tr("Default", "默认"),
                                                ));
                                            }
                                            items.extend(c.effort_options.iter().map(|option| {
                                                SelectItem::new(
                                                    option.id.clone(),
                                                    option.name.clone(),
                                                )
                                            }));
                                            items
                                        })
                                    })
                                    .value(move || {
                                        self.controls.with(|c| match &c.effort {
                                            Some(id) => Some(SharedString::from(id.clone())),
                                            None if c.allow_default_effort => {
                                                Some(SharedString::from(DEFAULT_EFFORT))
                                            }
                                            None => None,
                                        })
                                    })
                                    .on_change(move |value: &Option<SharedString>| {
                                        let next = match value.as_deref() {
                                            Some(DEFAULT_EFFORT) | None => None,
                                            Some(id) => Some(id.to_owned()),
                                        };
                                        self.set_effort(next);
                                    })
                                    .disabled(move || self.pending.get())
                                    .accessibility_label(tr("Reasoning effort", "思考强度"))
                                    .item_class("rounded-[10px] focus:bg-accent")
                                    .popup_style(picker_popup_style)
                                    .render_item(|entry: &SelectEntry| {
                                        let test_id = if entry.value.as_ref() == DEFAULT_EFFORT {
                                            "chat-effort-default".to_owned()
                                        } else {
                                            format!("chat-effort-{}", entry.value)
                                        };
                                        picker_item(test_id, entry.title.to_string())
                                    })
                                    .trigger(picker_trigger("chat-effort-trigger", move || {
                                        self.controls.with(|c| match &c.effort {
                                            Some(id) => c
                                                .effort_options
                                                .iter()
                                                .find(|option| option.id == *id)
                                                .map(|option| option.name.clone())
                                                .unwrap_or_else(|| id.clone()),
                                            None => tr("Default", "默认").to_owned(),
                                        })
                                    })),
                            )
                    },
                ))
                .child(when(
                    move || self.controls.with(|c| !c.permission_modes.is_empty()),
                    move || {
                        view()
                            .gap(px(6.))
                            .child(label(|| tr("Permissions", "权限模式")))
                            .child(
                                select()
                                    .items(move || {
                                        self.controls.with(|c| {
                                            c.permission_modes
                                                .iter()
                                                .map(|mode| {
                                                    SelectItem::new(
                                                        mode.clone(),
                                                        permission_label(mode),
                                                    )
                                                })
                                                .collect::<Vec<_>>()
                                        })
                                    })
                                    .value(move || {
                                        self.controls.with(|c| {
                                            (!c.permission_mode.is_empty()).then(|| {
                                                SharedString::from(c.permission_mode.clone())
                                            })
                                        })
                                    })
                                    .on_change(move |value: &Option<SharedString>| {
                                        if let Some(mode) = value {
                                            self.set_permission_mode(mode.to_string());
                                        }
                                    })
                                    .disabled(move || self.pending.get())
                                    .accessibility_label(tr("Permissions", "权限模式"))
                                    .item_class("rounded-[10px] focus:bg-accent")
                                    .popup_style(picker_popup_style)
                                    .render_item(|entry: &SelectEntry| {
                                        picker_item(
                                            format!("chat-permission-{}", entry.value),
                                            entry.title.to_string(),
                                        )
                                    })
                                    .trigger(picker_trigger(
                                        "chat-permission-trigger",
                                        move || {
                                            permission_label(
                                                &self.controls.with(|c| c.permission_mode.clone()),
                                            )
                                        },
                                    )),
                            )
                    },
                )),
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
                    .child(icon(ICON_MORE, 22.0, BLUE)),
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
                    .child(view().w(px(36.)).h(px(5.)).rounded_full().bg(MUTED.opacity(0.28))),
            )
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .px(px(20.))
                    .pt(px(10.))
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

const DEFAULT_EFFORT: &str = "__default__";

fn model_value(model: &ModelOption) -> String {
    format!(
        "{}:{}",
        model.id,
        model.provider.clone().unwrap_or_default()
    )
}

pub(super) fn picker_trigger(
    id: &'static str,
    value: impl Fn() -> String + 'static,
) -> impl IntoElement {
    view()
        .test_id(id)
        .h(px(44.))
        .px(px(12.))
        .rounded(px(12.))
        .border_1()
        .border_color(MUTED.opacity(0.20))
        .bg(PANEL)
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .child(text(value).truncate().text_size(px(14.)).text_color(INK))
        .child(icon(ICON_CHEVRON_DOWN, 16.0, MUTED))
}

pub(super) fn picker_popup_style(
    s: nsh_core::element::StyleRefinement,
) -> nsh_core::element::StyleRefinement {
    s.pt(px(4.))
        .pl_safe_area_plus(px(4.))
        .pr_safe_area_plus(px(4.))
        .pb_safe_area_plus(px(4.))
        .rounded(px(14.))
        .border_1()
        .border_color(MUTED.opacity(0.18))
        .bg(PANEL)
}

pub(super) fn picker_item(test_id: String, label: String) -> AnyElement {
    view()
        .test_id(&test_id)
        .w_full()
        .px(px(10.))
        .py(px(9.))
        .child(text(label).text_size(px(14.)).text_color(INK))
        .into_element()
}

fn permission_label(mode: &str) -> String {
    match mode {
        "ask" => tr("Default permissions", "默认权限").to_owned(),
        "accept-edits" => tr("Auto accept edits", "允许编辑").to_owned(),
        "auto" => tr("Auto-review", "自动审批").to_owned(),
        "full-access" => tr("Full access", "完全访问").to_owned(),
        other => other.to_owned(),
    }
}
