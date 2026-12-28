//! Interface and speech preferences are independent. Both selectors use the
//! stored preference, not the language that happens to be effective today.

use super::*;
use crate::state::FollowUpBehavior;
use crate::ui::controls::{QUEUE_ICON, STEER_ICON, SegmentedOption, segmented_control};
use peno_chat_presentation::speech::{SPEECH_LANGUAGE_OPTIONS, SpeechLanguage};

pub(super) fn general_tab(store: Store) -> impl IntoElement {
    view()
        .w_full()
        .pt(px(31.0))
        .gap_4()
        .child(section_title("Language and speech", "语言与语音"))
        .child(settings_card(
            view()
                .px(px(19.0))
                .child(language_row("Interface language", "界面语言", interface_language(store)))
                .child(view().h(px(1.0)).bg(move || theme().border))
                .child(language_row("Speech recognition language", "语音识别语言", speech_language(store))),
        ))
        .child(view().pt(px(22.0)).child(section_title("Sessions", "会话")))
        .child(settings_card(
            view()
                .min_h(px(112.0))
                .px(px(19.0))
                .pt_5()
                .pb_4()
                .gap_3()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_4()
                        .child(setting_name("Refine session titles with AI", "使用 AI 精炼会话标题"))
                        .child(switch_control(
                            "setting-auto-title-summary",
                            move || store.auto_title_summary_signal().get(),
                            move |next: &bool| store.set_auto_title_summary(*next),
                            move || Some(tr("Refine session titles with AI", "使用 AI 精炼会话标题").into()),
                        )),
                )
                .child(view().max_w(px(485.0)).child(section_description(
                    "Use the first exchange to suggest a short, searchable name for each new conversation.",
                    "根据首轮对话，为每个新会话生成简短、便于搜索的标题。",
                ))),
        ))
        .child(follow_up_behavior_card(store))
}

fn follow_up_behavior_card(store: Store) -> impl IntoElement {
    settings_card(
        view()
            .w_full()
            .gap_3()
            .px(px(19.0))
            .pt_5()
            .pb_4()
            .child(field_label("Follow-ups while working", "运行中继续发送"))
            .child(section_description(
                "Queue waits for the next turn. Steer adds your message to the current turn when supported. In Claude Code, it interrupts the reply and starts a new turn.",
                "排队会等待当前回合结束后再发送。插入会尝试将消息加入当前回合（仅部分智能体支持）。在 Claude Code 中，插入会中断当前回复并开始新一轮。",
            ))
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

fn setting_name(en: &'static str, zh: &'static str) -> impl IntoElement {
    text(move || tr(en, zh))
        .flex_1()
        .min_w_0()
        .text_size(px(15.0))
        .line_height(px(22.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(move || theme().foreground)
}

fn language_row(en: &'static str, zh: &'static str, picker: impl IntoElement) -> impl IntoElement {
    view()
        .min_h(px(77.0))
        .flex_row()
        .items_center()
        .gap_4()
        .child(setting_name(en, zh))
        .child(view().w(px(201.0)).flex_none().child(picker))
}

fn interface_label(lang: LanguagePreference) -> String {
    match lang {
        LanguagePreference::Auto => tr("System default", "跟随系统"),
        LanguagePreference::English => "English".to_owned(),
        LanguagePreference::Chinese => "简体中文".to_owned(),
    }
}

fn interface_language(store: Store) -> impl IntoElement {
    let open = signal(false);
    let language = store.language_signal();
    app_select(
        open,
        true,
        move || {
            [
                LanguagePreference::Auto,
                LanguagePreference::English,
                LanguagePreference::Chinese,
            ]
            .into_iter()
            .map(|lang| SelectItem::new(lang.as_str(), interface_label(lang)))
            .collect()
        },
        move || Some(language.get().as_str().into()),
        move |value| {
            if let Some(lang) = value.as_deref().and_then(LanguagePreference::from_name) {
                store.set_language(lang);
            }
        },
        |_| {},
        move || Some(tr("Interface language", "界面语言").into()),
        move || tr("No languages available", "暂无可用语言"),
        move |entry| {
            let lang = LanguagePreference::from_name(&entry.value);
            OptionRow::new(format!("language-{}", entry.value), entry.title.to_string())
                .selected(move || Some(language.get()) == lang)
                .into_element()
        },
        select_trigger(
            "language-select",
            SelectTriggerTone::Outlined(SelectSize::Regular),
            true,
            move || open.get(),
            move || interface_label(language.get()),
            None,
            move || theme().card_foreground,
        ),
    )
}

fn speech_language(store: Store) -> impl IntoElement {
    let open = signal(false);
    let language = store.voice_language_signal();
    let label = |lang: SpeechLanguage| tr(lang.label_en(), lang.label_zh());
    app_select(
        open,
        true,
        move || {
            SPEECH_LANGUAGE_OPTIONS
                .iter()
                .map(|lang| SelectItem::new(lang.as_str(), label(*lang)))
                .collect()
        },
        move || Some(language.get().as_str().into()),
        move |value| {
            if let Some(value) = value {
                store.set_voice_language(SpeechLanguage::from_name(value));
            }
        },
        |_| {},
        move || Some(tr("Speech recognition language", "语音识别语言").into()),
        move || tr("No languages available", "暂无可用语言"),
        move |entry| {
            let lang = SpeechLanguage::from_name(&entry.value);
            OptionRow::new(
                format!("speech-lang-option-{}", entry.value),
                entry.title.to_string(),
            )
            .selected(move || language.get() == lang)
            .into_element()
        },
        select_trigger(
            "speech-language-select",
            SelectTriggerTone::Outlined(SelectSize::Regular),
            true,
            move || open.get(),
            move || label(language.get()),
            None,
            move || theme().card_foreground,
        ),
    )
}
