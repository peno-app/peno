//! Settings General tab: title naming, language and default agent/model.

use super::*;

pub(super) fn general_tab(store: Store) -> impl IntoElement {
    view()
        .w_full()
        .flex_col()
        .gap(px(24.0))
        .child(section_header(
            "General",
            "通用",
            "Defaults for new sessions in this app.",
            "此应用中新会话的默认设置。",
        ))
        .child(language_card(store))
        .child(title_naming_card(store))
}

fn title_naming_card(store: Store) -> impl IntoElement {
    let enabled = move || store.auto_title_summary_signal().get();
    settings_card(
        view()
            .w_full()
            .flex_row()
            .items_center()
            .gap(px(16.0))
            .px(px(20.0))
            .py(px(18.0))
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        text(move || tr("Refine session titles with AI", "使用 AI 精炼会话标题"))
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().card_foreground),
                    )
                    .child(
                        text(move || {
                            tr(
                                "After the first reply, make one lightweight tool-free call to improve the title. Off by default to avoid extra token usage.",
                                "首轮回复后发起一次轻量的无工具调用改进标题；默认关闭以避免额外 token 消耗。",
                            )
                        })
                            .text_size(px(12.5))
                            .text_color(move || theme().muted_foreground),
                    ),
            )
            .child(
                switch()
                    .test_id("setting-auto-title-summary")
                    .checked(enabled)
                    .on_change(move |next: &bool| store.set_auto_title_summary(*next))
                    .accessibility_label(move || {
                        Some(SharedString::from(format!(
                            "{}: {}",
                            tr("Refine session titles with AI", "使用 AI 精炼会话标题"),
                            if enabled() { tr("On", "已开启") } else { tr("Off", "已关闭") }
                        )))
                    })
                    .flex_none()
                    .cursor_pointer()
                    .track_style(|s| {
                        s.w(px(40.0))
                            .h(px(22.0))
                            .rounded(px(11.0))
                            .p(px(2.0))
                            .flex_row()
                            .items_center()
                            .bg(theme().muted)
                            .checked(|s| s.bg(theme().primary))
                    })
                    .thumb_style(|s| {
                        s.w(px(18.0))
                            .h(px(18.0))
                            .rounded(px(9.0))
                            .bg(AdaptiveColor::rgb(0xffffff, 0xffffff))
                            .ml(px(0.0))
                            .checked(|s| s.ml(px(18.0)))
                    }),
            ),
    )
}

fn language_card(store: Store) -> impl IntoElement {
    settings_card(
        view()
            .w_full()
            .flex_col()
            .gap(px(16.0))
            .px(px(20.0))
            .py(px(18.0))
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        text(move || tr("Language", "语言"))
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().card_foreground),
                    )
                    .child(
                        text(move || {
                            tr(
                                "Choose the language of the app interface. Auto follows your system language.",
                                "选择应用界面语言。自动会跟随系统语言。",
                            )
                        })
                        .text_size(px(12.5))
                        .text_color(move || theme().muted_foreground),
                    ),
            )
            .child(language_segmented(store)),
    )
}

fn language_segmented(store: Store) -> impl IntoElement {
    radio_group()
        .axis(Axis::Horizontal)
        .accessibility_label(move || Some(SharedString::from(tr("Language", "语言"))))
        .w_full()
        .flex_row()
        .gap(px(3.0))
        .p(px(4.0))
        .rounded(px(13.0))
        .border_1()
        .border_color(move || theme().border.opacity(0.45))
        .bg(move || theme().muted.opacity(0.55))
        .child(language_segment(
            store,
            LanguagePreference::Auto,
            "language-auto",
            "Auto",
            "自动",
        ))
        .child(language_segment(
            store,
            LanguagePreference::English,
            "language-en",
            "English",
            "English",
        ))
        .child(language_segment(
            store,
            LanguagePreference::Chinese,
            "language-zh",
            "简体中文",
            "简体中文",
        ))
}

fn language_segment(
    store: Store,
    preference: LanguagePreference,
    test_id: &'static str,
    label_en: &'static str,
    label_zh: &'static str,
) -> impl IntoElement {
    let selected = move || store.language_signal().get() == preference;
    radio()
        .test_id(test_id)
        .checked(move || store.language_signal().get() == preference)
        .accessibility_label(move || {
            Some(SharedString::from(format!(
                "{}: {}",
                tr("Language", "语言"),
                tr(label_en, label_zh)
            )))
        })
        .on_change(move |checked: &bool| {
            if *checked {
                store.set_language(preference);
            }
        })
        .flex_1()
        .flex_row()
        .items_center()
        .justify_center()
        .py(px(8.0))
        .px(px(10.0))
        .rounded(px(9.0))
        .border_1()
        .border_color(move || {
            if selected() {
                theme().border.opacity(0.7)
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .bg(move || {
            if selected() {
                theme().background.opacity(0.92)
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.opacity(0.85))
        .transition_colors()
        .active(|s| s.opacity(0.65))
        .cursor_pointer()
        .child(
            text(move || tr(label_en, label_zh))
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || {
                    if selected() {
                        theme().foreground
                    } else {
                        theme().muted_foreground
                    }
                }),
        )
}

pub(super) fn default_agent_card(store: Store) -> impl IntoElement {
    let open = signal(false);
    settings_card(
        view()
            .w_full()
            .flex_col()
            .gap(px(14.0))
            .px(px(20.0))
            .py(px(18.0))
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        text(move || tr("Default Agent for New Sessions", "新会话默认智能体"))
                            .role(AccessibilityRole::Header)
                            .accessibility_level(2)
                            .text_size(px(15.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().card_foreground),
                    )
                    .child(
                        text(move || {
                            tr(
                                "New sessions start with this agent selected. Existing sessions are unchanged.",
                                "新会话将默认选中此智能体，现有会话不受影响。",
                            )
                        })
                            .text_size(px(12.5))
                            .text_color(move || theme().muted_foreground),
                    ),
            )
            .child(
                select()
                    .w_full()
                    .items(move || {
                        store
                            .agents_signal()
                            .get()
                            .into_iter()
                            .filter(|status| store.is_status_selectable(status))
                            .map(|status| {
                                SelectItem::new(status.kind.as_str(), status.kind.display_name())
                            })
                            .collect::<Vec<_>>()
                    })
                    .value(move || {
                        Some(SharedString::from(
                            store.effective_default_agent().as_str(),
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
                            store.set_default_agent(kind);
                        }
                    })
                    .accessibility_label(tr("Default agent", "默认智能体"))
                    .popup_style(move |s| {
                        s.p(px(4.0))
                            .rounded(px(12.0))
                            .border_1()
                            .border_color(theme().border.opacity(0.45))
                            .bg(theme().card.opacity(0.96))
                    })
                    .empty(
                        view().px(px(10.0)).py(px(10.0)).child(
                            text(move || {
                                tr(
                                    "No agents available. Enable a detected agent first.",
                                    "没有可用的智能体。请先启用已检测到的智能体。",
                                )
                            })
                            .text_size(px(12.5))
                            .text_color(move || theme().muted_foreground),
                        ),
                    )
                    .render_item(move |entry: &SelectEntry| {
                        let Some(kind) = ProviderKind::from_name(&entry.value) else {
                            return text(entry.title.clone()).into_element();
                        };
                        default_agent_option(store, kind)
                    })
                    .trigger(
                        view()
                            .test_id("default-agent-select")
                            .w_full()
                            .h(px(40.0))
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .px(px(12.0))
                            .rounded(px(10.0))
                            .border_curve(BorderCurve::Continuous)
                            .border_1()
                            .border_color(move || theme().border.opacity(0.55))
                            .bg(move || theme().background.opacity(0.75))
                            .hover(|s| s.bg(move || theme().muted.opacity(0.55)))
                            .transition_colors()
                            .active(|s| s.opacity(0.75))
                            .cursor_pointer()
                            .child(dynamic(move || {
                                let kind = store.effective_default_agent();
                                agent_icon_tile(kind, 24.0).into_element()
                            }))
                            .child(
                                text(move || store.effective_default_agent().display_name())
                                    .flex_1()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(move || theme().card_foreground),
                            )
                            .child(
                                text(move || if open.get() { "▴" } else { "▾" })
                                    .text_size(px(12.0))
                                    .text_color(move || theme().muted_foreground),
                            ),
                    ),
            ),
    )
}

pub(super) fn default_model_card(store: Store) -> impl IntoElement {
    let open = signal(false);
    effect(move || {
        let kind = store.effective_default_agent();
        let _ = store.agent_models_signal().get();
        store.ensure_agent_models_loaded(kind);
    });
    settings_card(
        view()
            .w_full()
            .flex_col()
            .gap(px(14.0))
            .px(px(20.0))
            .py(px(18.0))
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        text(move || tr("Default Model for New Sessions", "新会话默认模型"))
                            .role(AccessibilityRole::Header)
                            .accessibility_level(2)
                            .text_size(px(15.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().card_foreground),
                    )
                    .child(
                        text(move || {
                            tr(
                                "New sessions start with this model for the selected default agent. Existing sessions are unchanged.",
                                "新会话将在所选默认智能体下默认使用此模型，现有会话不受影响。",
                            )
                        })
                            .text_size(px(12.5))
                            .text_color(move || theme().muted_foreground),
                    ),
            )
            .child(default_model_select(store, open)),
    )
}

fn default_model_select(store: Store, open: Signal<bool>) -> impl IntoElement {
    select()
        .w_full()
        .items(move || {
            let kind = store.effective_default_agent();
            let catalog = store.agent_model_catalog(kind);
            let mut items = vec![SelectItem::new(
                DEFAULT_MODEL_VALUE,
                tr("Default", "默认"),
            )];
            if catalog.loaded {
                items.extend(catalog.models.into_iter().map(|model| {
                    SelectItem::new(model.key(), model_option_title(&model))
                }));
            } else {
                items.push(
                    SelectItem::new(
                        LOADING_MODEL_VALUE,
                        tr("Loading models…", "正在加载模型…"),
                    )
                    .disabled(true),
                );
            }
            items
        })
        .value(move || {
            let kind = store.effective_default_agent();
            let current = store.default_model_for(kind)?;
            store
                .agent_model_catalog(kind)
                .models
                .into_iter()
                .find(|option| current.same_model(option))
                .map(|option| SharedString::from(option.key()))
        })
        .open(move || Some(open.get()))
        .on_open_change(move |event: &SelectEvent| {
            if let SelectEvent::OpenChange(next, _) = event {
                open.set(*next);
                if *next {
                    store.ensure_agent_models_loaded(store.effective_default_agent());
                }
            }
        })
        .on_change(move |value: &Option<SharedString>| {
            let kind = store.effective_default_agent();
            match value.as_deref() {
                Some(DEFAULT_MODEL_VALUE) => store.set_default_model(kind, None),
                Some(key) => {
                    if let Some(model) = store
                        .agent_model_catalog(kind)
                        .models
                        .into_iter()
                        .find(|model| model.key() == key)
                    {
                        store.set_default_model(kind, Some(model));
                    }
                }
                None => {}
            }
        })
        .accessibility_label(move || {
            Some(SharedString::from(format!(
                "{}: {}",
                tr("Default model", "默认模型"),
                default_model_label(store)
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
        .empty(
            view().px(px(10.0)).py(px(10.0)).child(
                text(move || {
                    tr(
                        "No models available. Keep the provider default.",
                        "暂无可用模型，将使用智能体默认模型。",
                    )
                })
                .text_size(px(12.5))
                .text_color(move || theme().muted_foreground),
            ),
        )
        .render_item(move |entry: &SelectEntry| {
            if entry.value.as_ref() == DEFAULT_MODEL_VALUE {
                return default_model_default_option(store);
            }
            let kind = store.effective_default_agent();
            let model = store
                .agent_model_catalog(kind)
                .models
                .into_iter()
                .find(|model| model.key() == entry.value.as_ref());
            match model {
                Some(model) => default_model_option(store, model),
                None => text(entry.title.clone()).into_element(),
            }
        })
        .trigger(
            view()
                .test_id("default-model-select")
                .w_full()
                .h(px(40.0))
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .px(px(12.0))
                .rounded(px(10.0))
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .border_color(move || theme().border.opacity(0.55))
                .bg(move || theme().background.opacity(0.75))
                .hover(|s| s.bg(move || theme().muted.opacity(0.55)))
                .transition_colors()
                .active(|s| s.opacity(0.75))
                .cursor_pointer()
                .child(dynamic(move || {
                    let kind = store.effective_default_agent();
                    agent_icon_tile(kind, 24.0).into_element()
                }))
                .child(
                    text(move || default_model_label(store))
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(13.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || theme().card_foreground)
                        .truncate(),
                )
                .child(
                    text(move || if open.get() { "▴" } else { "▾" })
                        .text_size(px(12.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
}

fn model_option_title(model: &ModelInfo) -> String {
    match model.provider.clone().filter(|provider| !provider.is_empty()) {
        Some(provider) => format!("{} ({provider})", model.name),
        None => model.name.clone(),
    }
}

fn model_label(model: &ModelInfo) -> String {
    match &model.credit_multiplier {
        Some(multiplier) => format!("{} · {multiplier}", model.name),
        None => model.name.clone(),
    }
}

fn default_model_label(store: Store) -> String {
    let kind = store.effective_default_agent();
    match store.default_model_for(kind) {
        Some(model) => model_label(&model),
        None => tr("Default", "默认"),
    }
}

fn default_model_default_option(store: Store) -> AnyElement {
    let selected = move || {
        let kind = store.effective_default_agent();
        store.default_model_for(kind).is_none()
    };
    view()
        .test_id("default-model-default")
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .px(px(10.0))
        .py(px(9.0))
        .rounded(px(8.0))
        .bg(move || {
            if selected() {
                theme().secondary
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.bg(move || theme().muted))
        .transition_colors()
        .cursor_pointer()
        .child(
            text(move || tr("Default", "默认"))
                .flex_1()
                .text_size(px(13.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().card_foreground),
        )
        .child(
            text(move || tr("Provider default", "智能体默认"))
                .text_size(px(11.5))
                .text_color(move || theme().muted_foreground),
        )
        .child(
            text(move || if selected() { "✓" } else { "" })
                .text_size(px(13.0))
                .text_color(move || theme().primary),
        )
        .into_element()
}

fn default_model_option(store: Store, model: ModelInfo) -> AnyElement {
    let selected_bg = {
        let model = model.clone();
        move || {
            let kind = store.effective_default_agent();
            store
                .default_model_for(kind)
                .is_some_and(|current| current.same_model(&model))
        }
    };
    let selected_check = {
        let model = model.clone();
        move || {
            let kind = store.effective_default_agent();
            store
                .default_model_for(kind)
                .is_some_and(|current| current.same_model(&model))
        }
    };
    let provider = model.provider.clone().unwrap_or_default();
    let mut row = view()
        .test_id(&format!("default-model-option-{}", model.key()))
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .px(px(10.0))
        .py(px(9.0))
        .rounded(px(8.0))
        .bg(move || {
            if selected_bg() {
                theme().secondary
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.bg(move || theme().muted))
        .transition_colors()
        .cursor_pointer()
        .child(
            text(model.name.clone())
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(13.0))
                .text_color(move || theme().card_foreground)
                .truncate(),
        );
    if let Some(multiplier) = model.credit_multiplier.clone() {
        row = row.child(
            view()
                .test_id(&format!("default-model-multiplier-{}", model.key()))
                .flex_none()
                .px(px(5.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(move || theme().foreground.opacity(0.06))
                .child(
                    text(multiplier)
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
        text(move || if selected_check() { "✓" } else { "" })
            .text_size(px(13.0))
            .text_color(move || theme().primary),
    )
    .into_element()
}

fn default_agent_option(store: Store, kind: ProviderKind) -> AnyElement {
    let selected = move || store.effective_default_agent() == kind;
    view()
        .test_id(match kind {
            ProviderKind::Claude => "default-agent-claude",
            ProviderKind::Pi => "default-agent-pi",
            ProviderKind::Codex => "default-agent-codex",
            ProviderKind::Qoder => "default-agent-qoder",
            ProviderKind::CodeBuddy => "default-agent-codebuddy",
            ProviderKind::Antigravity => "default-agent-antigravity",
        })
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .px(px(10.0))
        .py(px(9.0))
        .rounded(px(8.0))
        .bg(move || {
            if selected() {
                theme().secondary
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.bg(move || theme().muted))
        .transition_colors()
        .cursor_pointer()
        .child(agent_icon_tile(kind, 24.0))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_col()
                .gap(px(1.0))
                .child(
                    text(kind.display_name())
                        .text_size(px(13.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || theme().card_foreground),
                )
                .child(
                    text(kind.command())
                        .text_size(px(11.5))
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(when(
            move || selected(),
            move || {
                text("✓")
                    .text_size(px(13.0))
                    .text_color(move || theme().primary)
            },
        ))
        .into_element()
}
