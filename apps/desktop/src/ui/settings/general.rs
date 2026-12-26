//! Settings General tab: language and title naming.

use super::*;
use crate::state::FollowUpBehavior;

pub(super) fn general_tab(store: Store) -> impl IntoElement {
    view()
        .w_full()
        .flex_col()
        .gap(px(24.0))
        .child(section_description(
            "Defaults for new sessions in this app.",
            "此应用中新会话的默认设置。",
        ))
        .child(language_card(store))
        .child(speech_language_card(store))
        .child(title_naming_card(store))
        .child(follow_up_behavior_card(store))
}

fn follow_up_behavior_card(store: Store) -> impl IntoElement {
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
                        text(move || tr("Follow-ups while working", "运行中继续发送"))
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().card_foreground),
                    )
                    .child(
                        text(move || {
                            tr(
                                "Choose what happens when you send while the agent is running. Queue waits for the next turn. Steer injects into the running turn when supported; with Claude Code it interrupts the current reply and starts a new turn with your message.",
                                "选择智能体运行期间发送消息时的处理方式。排队会等待当前回合结束后再发送；插入会尝试直接加入当前回合（仅部分智能体支持），其中 Claude Code 会中断当前回复并开始新一轮。",
                            )
                        })
                            .text_size(px(12.5))
                            .text_color(move || theme().muted_foreground),
                    ),
            )
            .child(segmented_control(
                "Follow-ups while working",
                "运行中继续发送",
                move || store.follow_up_behavior_signal().get(),
                move |behavior| store.set_follow_up_behavior(behavior),
                vec![
                    SegmentedOption {
                        value: FollowUpBehavior::Queue,
                        test_id: "follow-up-queue",
                        label_en: "Queue",
                        label_zh: "排队",
                        icon: Some(QUEUE_ICON),
                    },
                    SegmentedOption {
                        value: FollowUpBehavior::Steer,
                        test_id: "follow-up-steer",
                        label_en: "Steer",
                        label_zh: "插入",
                        icon: Some(STEER_ICON),
                    },
                ],
            )),
    )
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
                switch_control(
                    "setting-auto-title-summary",
                    enabled,
                    move |next: &bool| store.set_auto_title_summary(*next),
                    move || {
                        Some(SharedString::from(format!(
                            "{}: {}",
                            tr("Refine session titles with AI", "使用 AI 精炼会话标题"),
                            if enabled() { tr("On", "已开启") } else { tr("Off", "已关闭") }
                        )))
                    },
                )
                .flex_none(),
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
    segmented_control(
        "Language",
        "语言",
        move || store.language_signal().get(),
        move |preference| store.set_language(preference),
        vec![
            SegmentedOption {
                value: LanguagePreference::Auto,
                test_id: "language-auto",
                label_en: "Auto",
                label_zh: "自动",
                icon: None,
            },
            SegmentedOption {
                value: LanguagePreference::English,
                test_id: "language-en",
                label_en: "English",
                label_zh: "English",
                icon: None,
            },
            SegmentedOption {
                value: LanguagePreference::Chinese,
                test_id: "language-zh",
                label_en: "简体中文",
                label_zh: "简体中文",
                icon: None,
            },
        ],
    )
}

fn speech_language_card(store: Store) -> impl IntoElement {
    use peno_chat_presentation::speech::SPEECH_LANGUAGE_OPTIONS;

    let open = signal(false);
    let option_label = |lang: peno_chat_presentation::speech::SpeechLanguage| -> String {
        if lang == peno_chat_presentation::speech::SpeechLanguage::System {
            let tag = crate::state::voice_prefs::effective_tag(lang);
            format!("{} ({tag})", tr("System default", "跟随系统"))
        } else {
            let name = if crate::i18n::chinese() {
                lang.label_zh()
            } else {
                lang.label_en()
            };
            format!("{name} ({})", lang.as_str())
        }
    };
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
                        text(move || tr("Speech recognition language", "语音识别语言"))
                            .role(AccessibilityRole::Header)
                            .accessibility_level(2)
                            .text_size(px(15.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().card_foreground),
                    )
                    .child(
                        text(move || {
                            tr(
                                "Language used for voice input in the message composer. System default follows your computer's language.",
                                "消息输入框语音转文字使用的识别语言。默认跟随电脑的系统语言。",
                            )
                        })
                        .text_size(px(12.5))
                        .text_color(move || theme().muted_foreground),
                    ),
            )
            .child(app_select(
                open,
                true,
                move || {
                    SPEECH_LANGUAGE_OPTIONS
                        .iter()
                        .map(|lang| SelectItem::new(lang.as_str(), option_label(*lang)))
                        .collect::<Vec<_>>()
                },
                move || {
                    Some(SharedString::from(
                        store.voice_language_signal().get().as_str(),
                    ))
                },
                move |value: &Option<SharedString>| {
                    if let Some(value) = value {
                        store.set_voice_language(
                            peno_chat_presentation::speech::SpeechLanguage::from_name(value),
                        );
                    }
                },
                |_| {},
                move || Some(SharedString::from(tr("Speech recognition language", "语音识别语言"))),
                move || tr("No languages available", "暂无可用语言").to_owned(),
                move |entry: &SelectEntry| {
                    let test_id = match entry.value.as_ref() {
                        "auto" => "speech-lang-option-auto",
                        "zh-CN" => "speech-lang-option-zh-CN",
                        "zh-TW" => "speech-lang-option-zh-TW",
                        "yue-CN" => "speech-lang-option-yue-CN",
                        "en-US" => "speech-lang-option-en-US",
                        "ja-JP" => "speech-lang-option-ja-JP",
                        _ => "speech-lang-option-ko-KR",
                    };
                    let value_str = entry.value.to_string();
                    OptionRow::new(test_id, entry.title.to_string())
                        .selected(move || {
                            store.voice_language_signal().get().as_str() == value_str.as_str()
                        })
                        .into_element()
                },
                select_trigger(
                    "speech-language-select",
                    SelectTriggerTone::Outlined(SelectSize::Regular),
                    true,
                    move || open.get(),
                    move || option_label(store.voice_language_signal().get()),
                    None,
                    move || theme().card_foreground,
                ),
            )),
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
            .child(app_select(
                open,
                true,
                move || {
                    store
                        .agents_signal()
                        .get()
                        .into_iter()
                        .filter(|status| store.is_status_selectable(status))
                        .map(|status| {
                            SelectItem::new(status.kind.as_str(), status.kind.display_name())
                        })
                        .collect::<Vec<_>>()
                },
                move || Some(SharedString::from(store.effective_default_agent().as_str())),
                move |value: &Option<SharedString>| {
                    if let Some(kind) = value.as_deref().and_then(ProviderKind::from_name) {
                        store.set_default_agent(kind);
                    }
                },
                |_| {},
                move || Some(SharedString::from(tr("Default agent", "默认智能体"))),
                move || {
                    tr(
                        "No agents available. Enable a detected agent first.",
                        "没有可用的智能体。请先启用已检测到的智能体。",
                    )
                    .to_owned()
                },
                move |entry: &SelectEntry| {
                    let Some(kind) = ProviderKind::from_name(&entry.value) else {
                        return OptionRow::new(
                            format!("default-agent-option-{}", entry.index),
                            entry.title.to_string(),
                        )
                        .into_element();
                    };
                    default_agent_option(store, kind)
                },
                select_trigger(
                    "default-agent-select",
                    SelectTriggerTone::Outlined(SelectSize::Regular),
                    true,
                    move || open.get(),
                    move || store.effective_default_agent().display_name().to_owned(),
                    Some(
                        dynamic(move || {
                            agent_icon_tile(store.effective_default_agent(), 24.0).into_element()
                        })
                        .into_element(),
                    ),
                    move || theme().card_foreground,
                ),
            )),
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
    app_select(
        open,
        true,
        move || {
            let kind = store.effective_default_agent();
            let catalog = store.agent_model_catalog(kind);
            let mut items = vec![SelectItem::new(DEFAULT_MODEL_VALUE, tr("Default", "默认"))];
            if catalog.loaded {
                items.extend(
                    catalog
                        .models
                        .into_iter()
                        .map(|model| SelectItem::new(model.key(), model_option_title(&model))),
                );
            } else {
                items.push(
                    SelectItem::new(LOADING_MODEL_VALUE, tr("Loading models…", "正在加载模型…"))
                        .disabled(true),
                );
            }
            items
        },
        move || {
            let kind = store.effective_default_agent();
            let current = store.default_model_for(kind)?;
            store
                .agent_model_catalog(kind)
                .models
                .into_iter()
                .find(|option| current.same_model(option))
                .map(|option| SharedString::from(option.key()))
        },
        move |value: &Option<SharedString>| {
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
        },
        move |opened: bool| {
            if opened {
                store.ensure_agent_models_loaded(store.effective_default_agent());
            }
        },
        move || {
            Some(SharedString::from(format!(
                "{}: {}",
                tr("Default model", "默认模型"),
                default_model_label(store)
            )))
        },
        move || {
            tr(
                "No models available. Keep the provider default.",
                "暂无可用模型，将使用智能体默认模型。",
            )
            .to_owned()
        },
        move |entry: &SelectEntry| {
            if entry.value.as_ref() == DEFAULT_MODEL_VALUE {
                return default_model_default_option(store);
            }
            if entry.value.as_ref() == LOADING_MODEL_VALUE {
                return OptionRow::new("default-model-loading", entry.title.to_string())
                    .into_element();
            }
            let kind = store.effective_default_agent();
            let model = store
                .agent_model_catalog(kind)
                .models
                .into_iter()
                .find(|model| model.key() == entry.value.as_ref());
            match model {
                Some(model) => default_model_option(store, model),
                None => OptionRow::new(
                    format!("default-model-option-{}", entry.value),
                    entry.title.to_string(),
                )
                .into_element(),
            }
        },
        select_trigger(
            "default-model-select",
            SelectTriggerTone::Outlined(SelectSize::Regular),
            true,
            move || open.get(),
            move || default_model_label(store),
            None,
            move || theme().card_foreground,
        ),
    )
}

fn model_option_title(model: &ModelInfo) -> String {
    match model
        .provider
        .clone()
        .filter(|provider| !provider.is_empty())
    {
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
    OptionRow::new("default-model-default", tr("Default", "默认"))
        .selected(move || {
            let kind = store.effective_default_agent();
            store.default_model_for(kind).is_none()
        })
        .into_element()
}

fn default_model_option(store: Store, model: ModelInfo) -> AnyElement {
    let key = model.key();
    let selected = {
        let model = model.clone();
        move || {
            store
                .default_model_for(store.effective_default_agent())
                .is_some_and(|current| current.same_model(&model))
        }
    };
    let mut row = OptionRow::new(format!("default-model-option-{key}"), model.name.clone())
        .selected(selected);
    if let Some(multiplier) = model.credit_multiplier.clone() {
        row = row.badge_with_test_id(format!("default-model-multiplier-{key}"), multiplier);
    }
    row.into_element()
}

fn default_agent_option(store: Store, kind: ProviderKind) -> AnyElement {
    let test_id = match kind {
        ProviderKind::Claude => "default-agent-claude",
        ProviderKind::Pi => "default-agent-pi",
        ProviderKind::Codex => "default-agent-codex",
        ProviderKind::Qoder => "default-agent-qoder",
        ProviderKind::CodeBuddy => "default-agent-codebuddy",
        ProviderKind::Antigravity => "default-agent-antigravity",
        ProviderKind::CommandCode => "default-agent-commandcode",
        ProviderKind::OpenCode => "default-agent-opencode",
        ProviderKind::Dsh => "default-agent-dsh",
        ProviderKind::Fx => "default-agent-fx",
    };
    OptionRow::new(test_id, kind.display_name())
        .leading(agent_icon_tile(kind, 24.0))
        .description(kind.command())
        .selected(move || store.effective_default_agent() == kind)
        .into_element()
}
