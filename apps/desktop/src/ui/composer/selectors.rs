//! Composer selectors: agent, permission mode, model and effort pickers.

use super::*;

/// Agent selector shown only before the first message: the agent is locked
/// once a session starts.
pub(super) fn agent_select(store: Store, session: SessionModel, open: Signal<bool>) -> impl IntoElement {
    select()
        .items(move || {
            store
                .agents_signal()
                .get()
                .into_iter()
                .filter(|status| status.selectable())
                .map(|status| SelectItem::new(status.kind.as_str(), status.kind.display_name()))
                .collect::<Vec<_>>()
        })
        .value(move || {
            Some(SharedString::from(
                session.meta.with(|meta| meta.provider.as_str()),
            ))
        })
        .open(move || Some(open.get()))
        .on_open_change(move |event: &SelectEvent| {
            if let SelectEvent::OpenChange(next, _) = event {
                open.set(*next);
            }
        })
        .on_change(move |value: &Option<SharedString>| {
            if let Some(kind) = value.as_deref().and_then(ProviderKind::from_name) {
                store.set_session_provider(session.id, kind);
            }
        })
        .accessibility_label(move || {
            Some(SharedString::from(format!(
                "{}: {}",
                tr("Agent", "智能体"),
                session.meta.with(|meta| meta.provider.display_name())
            )))
        })
        .item_class("rounded-[6px] focus:bg-accent")
        .popup_style(|s| {
            s.p(px(4.0))
                .rounded(px(12.0))
                .min_w(px(200.0))
                .border_1()
                .border_color(theme().border.opacity(0.45))
                .bg(theme().card.opacity(0.96))
        })
        .empty(
            view().px(px(10.0)).py(px(10.0)).child(
                text(move || {
                    tr(
                        "No agents available. Check Settings.",
                        "没有可用的智能体，请检查设置。",
                    )
                })
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground),
            ),
        )
        .render_item(move |entry: &SelectEntry| {
            let Some(kind) = ProviderKind::from_name(&entry.value) else {
                return text(entry.title.clone()).into_element();
            };
            agent_option(session, kind)
        })
        .trigger(agent_trigger(session))
}

fn agent_trigger(session: SessionModel) -> impl IntoElement {
    view()
        .test_id("agent-select")
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(10.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.30))
        .bg(move || theme().foreground.opacity(0.05))
        .hover(|s| s.bg(move || theme().foreground.opacity(0.10)))
        .transition_colors()
        .active(|s| s.opacity(0.7))
        .cursor_pointer()
        .child(dynamic(move || {
            let kind = session.meta.with(|meta| meta.provider);
            svg(ImageSrc::svg_markup(provider_icon(kind)))
                .flex_none()
                .w(px(15.0))
                .h(px(15.0))
                .into_element()
        }))
        .child(
            text(move || {
                format!(
                    "{}: {} ▾",
                    tr("Agent", "智能体"),
                    session.meta.with(|meta| meta.provider.display_name())
                )
            })
            .text_size(px(12.0))
            .text_color(move || theme().foreground)
            .truncate(),
        )
}

fn agent_option(session: SessionModel, kind: ProviderKind) -> AnyElement {
    let is_current = move || session.meta.with(|meta| meta.provider == kind);
    view()
        .test_id(match kind {
            ProviderKind::Claude => "agent-option-claude",
            ProviderKind::Pi => "agent-option-pi",
            ProviderKind::Codex => "agent-option-codex",
            ProviderKind::Qoder => "agent-option-qoder",
            ProviderKind::CodeBuddy => "agent-option-codebuddy",
        })
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .bg(move || {
            if is_current() {
                theme().accent
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .cursor_pointer()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    svg(ImageSrc::svg_markup(provider_icon(kind)))
                        .flex_none()
                        .w(px(15.0))
                        .h(px(15.0)),
                )
                .child(text(kind.display_name()).text_size(px(13.0))),
        )
        .child(
            text(move || if is_current() { "✓" } else { "" })
                .text_size(px(12.0))
                .text_color(move || theme().primary),
        )
        .into_element()
}

fn permission_mode_label(mode: PermissionMode) -> String {
    match mode {
        PermissionMode::Ask => tr("Ask for approval", "询问审批"),
        PermissionMode::FullAccess => tr("Full access", "完全访问"),
    }
}

fn permission_mode_description(mode: PermissionMode) -> String {
    match mode {
        PermissionMode::Ask => tr(
            "Approve tools before they run",
            "工具运行前需要确认",
        ),
        PermissionMode::FullAccess => tr(
            "Run tools without asking for approval",
            "自动允许工具调用，不再询问",
        ),
    }
}

pub(super) fn permission_select(store: Store, session: SessionModel, open: Signal<bool>) -> impl IntoElement {
    select()
        .items(move || {
            let kind = session.meta.with(|meta| meta.provider);
            provider::provider(kind)
                .permission_modes()
                .iter()
                .copied()
                .map(|mode| SelectItem::new(mode.as_str(), permission_mode_label(mode)))
                .collect::<Vec<_>>()
        })
        .value(move || {
            Some(SharedString::from(
                session.meta.with(|meta| meta.permission_mode.as_str()),
            ))
        })
        .open(move || Some(open.get()))
        .on_open_change(move |event: &SelectEvent| {
            if let SelectEvent::OpenChange(next, _) = event {
                open.set(*next);
            }
        })
        .on_change(move |value: &Option<SharedString>| {
            if let Some(mode) = value.as_deref().and_then(PermissionMode::from_name) {
                store.request_session_permission_mode(session.id, mode);
            }
        })
        .accessibility_label(move || {
            Some(SharedString::from(format!(
                "{}: {}",
                tr("Permissions", "权限"),
                permission_mode_label(session.meta.with(|meta| meta.permission_mode))
            )))
        })
        .item_class("rounded-[6px] focus:bg-accent")
        .popup_style(|s| {
            s.p(px(4.0))
                .rounded(px(12.0))
                .min_w(px(240.0))
                .border_1()
                .border_color(theme().border.opacity(0.45))
                .bg(theme().card.opacity(0.96))
        })
        .render_item(move |entry: &SelectEntry| {
            match PermissionMode::from_name(&entry.value) {
                Some(mode) => permission_option(session, mode),
                None => text(entry.title.clone()).into_element(),
            }
        })
        .trigger(
            view()
                .test_id("permission-select")
                .min_w(px(0.0))
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(10.0))
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .border_color(move || theme().border.opacity(0.30))
                .bg(move || theme().foreground.opacity(0.05))
                .hover(|s| s.bg(move || theme().foreground.opacity(0.10)))
                .transition_colors()
                .active(|s| s.opacity(0.7))
                .cursor_pointer()
                .child(
                    text(move || {
                        format!(
                            "{}: {} ▾",
                            tr("Permissions", "权限"),
                            permission_mode_label(session.meta.with(|meta| meta.permission_mode))
                        )
                    })
                    .text_size(px(12.0))
                    .text_color(move || match session.meta.with(|meta| meta.permission_mode) {
                        PermissionMode::FullAccess => theme().destructive,
                        PermissionMode::Ask => theme().foreground,
                    })
                    .truncate(),
                ),
        )
}

fn permission_option(session: SessionModel, mode: PermissionMode) -> AnyElement {
    let test_id = format!("permission-option-{}", mode.as_str());
    view()
        .test_id(&test_id)
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .bg(move || {
            if session.meta.with(|meta| meta.permission_mode == mode) {
                theme().accent
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .cursor_pointer()
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_col()
                .child(
                    text(permission_mode_label(mode))
                        .text_size(px(13.0))
                        .text_color(move || match mode {
                            PermissionMode::FullAccess => theme().destructive,
                            PermissionMode::Ask => theme().foreground,
                        }),
                )
                .child(
                    text(permission_mode_description(mode))
                        .text_size(px(11.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            text(move || {
                if session.meta.with(|meta| meta.permission_mode == mode) {
                    "✓"
                } else {
                    ""
                }
            })
            .text_size(px(12.0))
            .text_color(move || theme().primary),
        )
        .into_element()
}

fn effort_label(id: &str, fallback: &str) -> String {
    match id {
        "off" | "none" | "disabled" => tr("Off", "关闭"),
        "enabled" => tr("Default", "默认"),
        "minimal" => tr("Minimal", "极简"),
        "low" => tr("Low", "低"),
        "medium" => tr("Medium", "中"),
        "high" => tr("High", "高"),
        "xhigh" => tr("Extra high", "超高"),
        "max" => tr("Max", "最高"),
        _ if !fallback.is_empty() => fallback.to_owned(),
        _ => id.to_owned(),
    }
}

fn selected_effort_label(state: &EffortState) -> String {
    match &state.selected {
        Some(id) => state
            .options
            .iter()
            .find(|option| option.id == *id)
            .map(|option| effort_label(&option.id, &option.label))
            .unwrap_or_else(|| effort_label(id, id)),
        None => tr("Default", "默认"),
    }
}

pub(super) fn effort_select(store: Store, session: SessionModel, open: Signal<bool>) -> impl IntoElement {
    let effort = session.effort;
    select()
        .items(move || {
            let state = effort.get();
            let mut items = Vec::new();
            if state.allow_default {
                items.push(SelectItem::new(
                    DEFAULT_EFFORT_VALUE,
                    tr("Default", "默认"),
                ));
            }
            items.extend(state.options.into_iter().map(|option| {
                let label = effort_label(&option.id, &option.label);
                SelectItem::new(option.id, label)
            }));
            items
        })
        .value(move || {
            effort.with(|state| match &state.selected {
                Some(id) => Some(SharedString::from(id.clone())),
                None if state.allow_default => Some(SharedString::from(DEFAULT_EFFORT_VALUE)),
                None => None,
            })
        })
        .open(move || Some(open.get()))
        .on_open_change(move |event: &SelectEvent| {
            if let SelectEvent::OpenChange(next, _) = event {
                open.set(*next);
                if *next && effort.with(|state| state.options.is_empty()) {
                    store.ensure_models_loaded(session.id);
                }
            }
        })
        .on_change(move |value: &Option<SharedString>| {
            let next = match value.as_deref() {
                Some(DEFAULT_EFFORT_VALUE) | None => None,
                Some(id) => Some(id.to_owned()),
            };
            store.set_session_effort(session.id, next);
        })
        .accessibility_label(move || {
            Some(SharedString::from(format!(
                "{}: {}",
                tr("Thinking", "思考程度"),
                selected_effort_label(&effort.get())
            )))
        })
        .item_class("rounded-[6px] focus:bg-accent")
        .popup_style(|s| {
            s.p(px(4.0))
                .rounded(px(12.0))
                .min_w(px(160.0))
                .border_1()
                .border_color(theme().border.opacity(0.45))
                .bg(theme().card.opacity(0.96))
        })
        .empty(view().px(px(10.0)).py(px(10.0)).child(
            text(move || {
                if session.models_loaded.get() {
                    tr(
                        "No thinking effort options for this model",
                        "当前模型没有思考程度选项",
                    )
                } else {
                    tr("Loading effort levels…", "正在加载思考程度…")
                }
            })
            .text_size(px(12.5))
            .text_color(move || theme().muted_foreground),
        ))
        .render_item(move |entry: &SelectEntry| {
            let value = if entry.value.as_ref() == DEFAULT_EFFORT_VALUE {
                None
            } else {
                Some(entry.value.to_string())
            };
            effort_option(session, value, entry.title.to_string())
        })
        .trigger(
            view()
                .test_id("effort-select")
                .min_w(px(0.0))
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(10.0))
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .border_color(move || theme().border.opacity(0.30))
                .bg(move || theme().foreground.opacity(0.05))
                .hover(|s| s.bg(move || theme().foreground.opacity(0.10)))
                .transition_colors()
                .active(|s| s.opacity(0.7))
                .cursor_pointer()
                .child(
                    text(move || {
                        format!(
                            "{}: {} ▾",
                            tr("Thinking", "思考程度"),
                            selected_effort_label(&effort.get())
                        )
                    })
                    .text_size(px(12.0))
                    .text_color(move || theme().foreground)
                    .truncate(),
                ),
        )
}

fn effort_option(session: SessionModel, value: Option<String>, label: String) -> AnyElement {
    let test_id = match &value {
        Some(id) => format!("effort-option-{id}"),
        None => "effort-option-default".to_owned(),
    };
    let value_bg = value.clone();
    let value_check = value;
    view()
        .test_id(&test_id)
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .bg(move || {
            if session.effort.with(|state| state.selected == value_bg) {
                theme().accent
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .cursor_pointer()
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || theme().foreground),
        )
        .child(
            text(move || {
                if session.effort.with(|state| state.selected == value_check) {
                    "✓"
                } else {
                    ""
                }
            })
            .text_size(px(12.0))
            .text_color(move || theme().primary),
        )
        .into_element()
}

pub(super) fn model_select(store: Store, session: SessionModel, open: Signal<bool>) -> impl IntoElement {
    select()
        .items(move || {
            session
                .models
                .get()
                .into_iter()
                .map(|model| {
                    let title = match model.provider.clone().filter(|provider| !provider.is_empty()) {
                        Some(provider) => format!("{} ({provider})", model.name),
                        None => model.name.clone(),
                    };
                    SelectItem::new(model.key(), title)
                })
                .collect::<Vec<_>>()
        })
        .value(move || {
            let current = session.meta.get().model;
            let current = current?;
            session
                .models
                .get()
                .into_iter()
                .find(|option| same_model(&current, option))
                .map(|option| SharedString::from(option.key()))
        })
        .open(move || Some(open.get()))
        .on_open_change(move |event: &SelectEvent| {
            if let SelectEvent::OpenChange(next, _) = event {
                open.set(*next);
                if *next {
                    store.ensure_models_loaded(session.id);
                }
            }
        })
        .on_change(move |value: &Option<SharedString>| {
            let Some(key) = value.as_deref() else {
                return;
            };
            if let Some(model) = session
                .models
                .get()
                .into_iter()
                .find(|model| model.key() == key)
            {
                store.set_session_model(session.id, model);
            }
        })
        .accessibility_label(move || {
            Some(SharedString::from(format!(
                "{}: {}",
                tr("Model", "模型"),
                current_model_label(session)
            )))
        })
        .item_class("rounded-[6px] focus:bg-accent")
        .popup_style(|s| {
            s.p(px(4.0))
                .rounded(px(12.0))
                .min_w(px(240.0))
                .border_1()
                .border_color(theme().border.opacity(0.45))
                .bg(theme().card.opacity(0.96))
        })
        .empty(view().px(px(10.0)).py(px(10.0)).child(
            text(move || {
                if session.models_loaded.get() {
                    tr("No models available", "暂无可用模型")
                } else {
                    tr("Loading models…", "正在加载模型…")
                }
            })
            .text_size(px(12.5))
            .text_color(move || theme().muted_foreground),
        ))
        .render_item(move |entry: &SelectEntry| {
            let model = session
                .models
                .get()
                .into_iter()
                .find(|model| model.key() == entry.value.as_ref());
            match model {
                Some(model) => model_option(session, model),
                None => text(entry.title.clone()).into_element(),
            }
        })
        .trigger(
            view()
                .test_id("model-select")
                .min_w(px(0.0))
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(10.0))
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .border_color(move || theme().border.opacity(0.30))
                .bg(move || theme().foreground.opacity(0.05))
                .hover(|s| s.bg(move || theme().foreground.opacity(0.10)))
                .transition_colors()
                .active(|s| s.opacity(0.7))
                .cursor_pointer()
                .child(
                    view().child(
                        text(move || {
                            format!(
                                "{}: {}",
                                tr("Model", "模型"),
                                current_model_label(session)
                            )
                        })
                        .text_size(px(12.0))
                        .text_color(move || theme().foreground)
                        .truncate(),
                    ),
                ),
        )
}

fn model_option(session: SessionModel, model: ModelInfo) -> AnyElement {
    let option_bg = model.clone();
    let option_check = model.clone();
    let provider = model.provider.clone().unwrap_or_default();
    let mut row = view()
        .test_id(&format!("model-option-{}", model.key()))
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .bg(move || {
            if option_is_current(session, &option_bg) {
                theme().accent
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .cursor_pointer()
        .child(
            text(model.name.clone())
                .flex_1()
                .text_size(px(13.0))
                .text_color(move || theme().foreground)
                .truncate(),
        );
    if let Some(multiplier) = model.credit_multiplier.clone() {
        let label = multiplier.clone();
        row = row.child(
            view()
                .test_id(&format!("model-multiplier-{}", model.key()))
                .flex_none()
                .px(px(5.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(move || theme().foreground.opacity(0.06))
                .child(
                    text(move || label.clone())
                        .text_size(px(10.5))
                        .text_color(move || theme().muted_foreground),
                ),
        );
    }
    row.child(
        text(provider)
            .text_size(px(11.0))
            .text_color(move || theme().muted_foreground),
    )
    .child(
        text(move || {
            if option_is_current(session, &option_check) {
                "✓"
            } else {
                ""
            }
        })
        .text_size(px(12.0))
        .text_color(move || theme().primary),
    )
    .into_element()
}

fn option_is_current(session: SessionModel, option: &ModelInfo) -> bool {
    session
        .meta
        .with(|meta| meta.model.as_ref().is_some_and(|current| same_model(current, option)))
}

/// Whether `current` (the session's current/observed model) refers to `option`.
fn same_model(current: &ModelInfo, option: &ModelInfo) -> bool {
    current.same_model(option)
}

fn model_display_name(model: &ModelInfo) -> String {
    match &model.credit_multiplier {
        Some(multiplier) => format!("{} · {multiplier}", model.name),
        None => model.name.clone(),
    }
}

fn current_model_label(session: SessionModel) -> String {
    let meta = session.meta.get();
    let models = session.models.get();
    match &meta.model {
        Some(current) => models
            .iter()
            .find(|option| same_model(current, option))
            .map(model_display_name)
            .unwrap_or_else(|| model_display_name(current)),
        None => tr("Default", "默认"),
    }
}
