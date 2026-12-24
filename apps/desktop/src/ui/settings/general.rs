//! Settings General tab: language, title naming and app updates.

use super::*;
use crate::state::UpdatePhase;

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
        .child(title_naming_card(store))
        .child(updates_card(store))
}

fn updates_card(store: Store) -> impl IntoElement {
    let phase = store.update_phase_signal();
    let info = store.update_info_signal();
    let version = store.current_version();
    let can_install = store.update_can_install();
    let busy = move || phase.get().is_busy();
    let unsupported = move || matches!(phase.get(), UpdatePhase::Unsupported);
    let action_disabled = move || {
        busy()
            || unsupported()
            || matches!(phase.get(), UpdatePhase::Available)
                && (!can_install || store.has_running_sessions())
    };
    let primary = move || {
        matches!(
            phase.get(),
            UpdatePhase::Available | UpdatePhase::Failed(_)
        )
    };
    let action_label = move || match phase.get() {
        UpdatePhase::Available => tr("Update & Restart", "更新并重启"),
        UpdatePhase::Failed(_) => tr("Try Again", "重试"),
        UpdatePhase::UpToDate => tr("Check Again", "再次检查"),
        UpdatePhase::Checking => tr("Checking…", "检查中…"),
        UpdatePhase::Downloading { .. } | UpdatePhase::Installing | UpdatePhase::Restarting => {
            tr("Updating…", "更新中…")
        }
        UpdatePhase::Unsupported | UpdatePhase::Idle => {
            tr("Check for Updates", "检查更新")
        }
    };
    let status = move || match phase.get() {
        UpdatePhase::Unsupported => {
            tr(
                "Update checks are available in packaged builds.",
                "正式打包版本支持检查更新。",
            )
        }
        UpdatePhase::Idle => tr(
            "Check GitHub Releases for a newer version.",
            "从 GitHub Releases 检查新版本。",
        ),
        UpdatePhase::Checking => tr("Checking for updates…", "正在检查更新…"),
        UpdatePhase::UpToDate => tr("You're up to date.", "已是最新版本。"),
        UpdatePhase::Available => match info.get() {
            Some(update) => format!(
                "{} {}",
                tr("Version available:", "可用版本："),
                update.version
            ),
            None => tr("A new version is available.", "有新版本可用。"),
        },
        UpdatePhase::Downloading { received, total } => match total {
            Some(total) if total > 0 => format!(
                "{} {:.0}%",
                tr("Downloading update…", "正在下载更新…"),
                received as f32 / total as f32 * 100.0
            ),
            _ => tr("Downloading update…", "正在下载更新…"),
        },
        UpdatePhase::Installing => tr("Installing update…", "正在安装更新…"),
        UpdatePhase::Restarting => {
            tr(
                "Restarting to finish the update…",
                "正在重启以完成更新…",
            )
        }
        UpdatePhase::Failed(error) => format!("{}: {}", tr("Update failed", "更新失败"), error),
    };
    let on_press = move || match phase.get() {
        UpdatePhase::Available => store.install_update(),
        UpdatePhase::Unsupported => {}
        _ => store.check_for_updates(),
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
                    .flex_row()
                    .items_center()
                    .gap(px(16.0))
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                text(move || tr("Updates", "软件更新"))
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || theme().card_foreground),
                            )
                            .child(
                                text(move || match version.as_deref() {
                                    Some(version) => format!(
                                        "{} {}",
                                        tr("Current version:", "当前版本："),
                                        version
                                    ),
                                    None => String::new(),
                                })
                                .text_size(px(12.5))
                                .text_color(move || theme().muted_foreground),
                            )
                            .child(
                                text(move || status())
                                    .test_id("update-status")
                                    .text_size(px(12.5))
                                    .text_color(move || theme().muted_foreground),
                            ),
                    )
                    .child(update_action_button(
                        action_label,
                        action_disabled,
                        primary,
                        on_press,
                    )),
            )
            .child(when(
                move || {
                    matches!(phase.get(), UpdatePhase::Available)
                        && info.get().is_some_and(|update| {
                            update
                                .notes
                                .as_deref()
                                .is_some_and(|notes| !notes.trim().is_empty())
                        })
                },
                move || {
                    text(move || {
                        info.get()
                            .and_then(|update| update.notes)
                            .unwrap_or_default()
                    })
                    .test_id("update-notes")
                    .text_size(px(12.5))
                    .text_color(move || theme().muted_foreground)
                },
            ))
            .child(when(
                move || matches!(phase.get(), UpdatePhase::Downloading { .. }),
                move || {
                    nsh_base::progress()
                        .w_full()
                        .value(move || match phase.get() {
                            UpdatePhase::Downloading {
                                received,
                                total: Some(total),
                            } if total > 0 => received as f32 / total as f32 * 100.0,
                            _ => 0.0,
                        })
                        .indeterminate(move || {
                            !matches!(
                                phase.get(),
                                UpdatePhase::Downloading {
                                    total: Some(total),
                                    ..
                                } if total > 0
                            )
                        })
                        .track_style(move |s| {
                            s.w_full()
                                .h(px(6.0))
                                .rounded(px(3.0))
                                .bg(move || theme().muted)
                                .overflow_hidden()
                        })
                        .indicator_style(move |s| {
                            s.h_full()
                                .rounded(px(3.0))
                                .bg(move || theme().primary)
                        })
                },
            ))
            .child(when(
                move || matches!(phase.get(), UpdatePhase::Available) && !can_install,
                move || {
                    text(move || {
                        tr(
                            "Move the app to a writable folder to enable updates.",
                            "请将应用移动到可写目录以启用更新。",
                        )
                    })
                    .text_size(px(12.0))
                    .text_color(move || theme().muted_foreground)
                },
            ))
            .child(when(
                move || {
                    matches!(phase.get(), UpdatePhase::Available)
                        && can_install
                        && store.has_running_sessions()
                },
                move || {
                    text(move || {
                        tr(
                            "Finish running sessions before updating.",
                            "请先等待运行中的会话结束再更新。",
                        )
                    })
                    .text_size(px(12.0))
                    .text_color(move || theme().muted_foreground)
                },
            )),
    )
}

fn update_action_button(
    label: impl Fn() -> String + Copy + 'static,
    disabled: impl Fn() -> bool + Copy + 'static,
    primary: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .test_id("update-action")
        .accessibility_label(move || Some(SharedString::from(label())))
        .disabled(move || disabled())
        .h(px(32.0))
        .px(px(12.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(8.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.45))
        .bg(move || {
            if primary() && !disabled() {
                theme().primary
            } else {
                theme().background.opacity(0.55)
            }
        })
        .hover(move |s| {
            if primary() && !disabled() {
                s.opacity(0.88)
            } else {
                s.bg(move || theme().muted.opacity(0.55))
            }
        })
        .active(|s| s.opacity(0.7))
        .transition_colors()
        .cursor_pointer()
        .opacity(move || if disabled() { 0.55_f32 } else { 1.0_f32 })
        .on_press(move |_: &()| on_press())
        .child(
            text(move || label())
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || {
                    if primary() && !disabled() {
                        theme().primary_foreground
                    } else {
                        theme().foreground
                    }
                }),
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
                return OptionRow::new(
                    "default-model-loading",
                    entry.title.to_string(),
                )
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
    OptionRow::new(
        "default-model-default",
        tr("Default", "默认"),
    )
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
    let mut row = OptionRow::new(
        format!("default-model-option-{key}"),
        model.name.clone(),
    )
    .selected(selected);
    if let Some(multiplier) = model.credit_multiplier.clone() {
        row = row.badge_with_test_id(
            format!("default-model-multiplier-{key}"),
            multiplier,
        );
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
