//! Bot editor: identity, launch defaults and the two files sent with every message.

use nsh_base::{radio, radio_group, theme};
use nsh_core::prelude::*;
use nsh_core::{DialogButton, DialogButtonStyle};

use super::automations::{TRASH_ICON, editor};
use super::bot_avatars::avatar_view;
use super::controls::{
    Button, ButtonTone, ControlSize, control_icon, feedback_ms, modal_dialog, modal_header,
};
use super::usage::panel;
use crate::i18n::tr;
use crate::state::{
    BOT_DOC_MAX_CHARS, BotId, BotInput, BotSettingsTarget, Store, default_bot_memory,
    default_bot_soul,
};

pub(super) fn welcome(store: Store) -> impl IntoElement {
    let empty = computed(move || store.bots_signal().with(Vec::is_empty));
    view()
        .test_id("bots-welcome")
        .flex_1()
        .w_full()
        .child(panel::header(super::BOT_ICON, || tr("Bots", "Bot")))
        .child(scroll().flex_1().w_full().child(
            super::chat_column().child(
                panel::empty(
                    "bots-empty-icon",
                    super::BOT_ICON,
                    move || {
                        if empty.get() {
                            tr("Create your first bot", "创建第一个 Bot")
                        } else {
                            tr("Choose a bot", "选择 Bot")
                        }
                    },
                    move || {
                        if empty.get() {
                            tr(
                                "Give your bot a persona and memory. It can work with or without a project folder.",
                                "为 Bot 设置人格和记忆。它可以独立运行，也可以绑定工作区。",
                            )
                        } else {
                            tr("Select a bot to continue its conversation.", "从列表中选择一个 Bot 继续对话。")
                        }
                    },
                )
                .child(
                    Button::tr("New Bot", "新建 Bot")
                        .test_id("bot-empty-create")
                        .tone(ButtonTone::Primary)
                        .size(ControlSize::Lg)
                        .on_press(move || store.open_new_bot())
                        .into_element(),
                ),
            ),
        ))
}

pub(crate) fn bot_settings(store: Store, target: BotSettingsTarget) -> impl IntoElement {
    let bot = match target {
        BotSettingsTarget::New => None,
        BotSettingsTarget::Bot(id) => store.bot(id),
    };
    let id = bot.as_ref().map(|bot| bot.id);
    let (soul, memory) = id.map(|id| store.bot_docs(id)).unwrap_or_default();
    // Editing a large document must not invalidate the other document, the
    // model catalog or the avatar buttons on every keystroke.
    let soul = signal(soul);
    let memory = signal(memory);
    let name = signal(bot.as_ref().map(|b| b.name.clone()).unwrap_or_default());
    let summary = signal(bot.as_ref().map(|b| b.summary.clone()).unwrap_or_default());
    let avatar = signal(
        bot.as_ref()
            .map(|b| b.avatar_id().to_owned())
            .unwrap_or_else(|| store.suggested_bot_avatar()),
    );
    let enabled = signal(bot.as_ref().is_none_or(|b| b.enabled));
    let defaults = signal(
        bot.map(|b| editor::Target {
            workspace_path: b.workspace_path,
            provider: b.provider,
            model: b.model,
            effort: b.effort,
            permission_mode: b.permission_mode,
        })
        .unwrap_or_else(|| editor::Target::new(store, true)),
    );
    let full_access = defaults.with_untracked(|t| t.permission_mode == "full-access");
    let notice = signal(None::<String>);
    let title = move || {
        if id.is_some() {
            tr("Bot Settings", "Bot 设置")
        } else {
            tr("New Bot", "新建 Bot")
        }
    };
    let close = move || store.close_bot_settings();
    let save = move || {
        let target = defaults.get_untracked();
        let confirm = !full_access && target.permission_mode == "full-access";
        let name = name.get_untracked();
        let summary = summary.get_untracked();
        let mut soul = soul.get_untracked();
        let mut memory = memory.get_untracked();
        if id.is_none() {
            if soul.trim().is_empty() {
                soul = default_bot_soul(&name, &summary);
            }
            if memory.trim().is_empty() {
                memory = default_bot_memory();
            }
        }
        let input = BotInput {
            name,
            summary,
            avatar: avatar.get_untracked(),
            workspace_path: target.workspace_path,
            provider: target.provider,
            model: target.model.filter(|m| !m.id.is_empty()),
            effort: target.effort,
            permission_mode: target.permission_mode,
            enabled: enabled.get_untracked(),
            soul,
            memory,
        };
        editor::save_with_permission(confirm, move || {
            spawn(async move {
                match store.save_bot(id, &input).await {
                    Ok(bot_id) => {
                        if id.is_none() {
                            store.open_bot(bot_id).await;
                        }
                        close();
                    }
                    Err(error) => notice.set(Some(error)),
                }
            });
        });
    };
    let sections = view()
        .w_full()
        .px_6()
        .py_3()
        .gap_4()
        .child(
            view()
                .w_full()
                .flex_row()
                .items_start()
                .flex_wrap()
                .gap_5()
                .child(editor::field(
                    || tr("Avatar", "头像"),
                    avatar_picker(avatar),
                ))
                .child(
                    editor::field(
                        || tr("Name", "名称"),
                        editor::input("bot-name", || tr("Name", "名称"))
                            .auto_focus(id.is_none())
                            .value(name)
                            .placeholder("Scout")
                            .on_change(move |value: &str| name.set(value.to_owned())),
                    )
                    .basis(move || px(224.0 * font_scale()))
                    .flex_grow(1.0)
                    .flex_shrink(1.0),
                ),
        )
        .child(editor::field(
            || tr("Summary", "简介"),
            editor::input("bot-summary", || tr("Summary", "简介"))
                .value(summary)
                .placeholder(move || {
                    tr(
                        "What this bot is for, in one sentence",
                        "用一句话说明这个 Bot 的用途",
                    )
                })
                .on_change(move |value: &str| summary.set(value.to_owned())),
        ))
        .child(editor::target_fields(store, defaults, "bot"))
        .child(
            editor::section(
                || tr("Persona and memory", "人格与记忆"),
                || tr("Sent with every message", "随每条消息发送"),
            )
            .child(doc_field("bot-soul", "SOUL.md", soul, || {
                tr(
                    "What this bot is for and how it should work…",
                    "这个 Bot 的用途与工作方式…",
                )
            }))
            .child(doc_field("bot-memory", "MEMORY.md", memory, || {
                tr(
                    "Durable facts and preferences for this bot…",
                    "这个 Bot 需要长期记住的事实与偏好…",
                )
            })),
        );
    let footer = editor::footer()
        .child(editor::enabled_switch("bot-enabled", enabled))
        .when_some(id, |row, id| {
            row.child(
                panel::action(
                    "bot-delete",
                    control_icon(TRASH_ICON, 16.0),
                    move || tr("Delete…", "删除…"),
                    move || window().width.0 < 500.0 * font_scale(),
                )
                .accessibility_label(move || Some(tr("Delete bot", "删除 Bot").into()))
                .border_color(AdaptiveColor::TRANSPARENT)
                .bg(move || super::theme::token_color("danger-bg", theme().muted))
                .text_color(move || theme().destructive)
                .hover(|s| s.bg(move || theme().destructive.opacity(0.18)))
                .on_press(move || confirm_delete_bot(store, id)),
            )
        })
        .child(editor::buttons("bot", id.is_none(), close, save));
    modal_dialog(
        "bot-settings-dialog",
        title,
        close,
        editor::card("bot-settings")
            .child(modal_header(title, "bot-settings-dismiss", close))
            .child(scroll().flex_1().min_h(px(0.0)).w_full().child(sections))
            .child(editor::notice("bot-settings-notice", notice))
            .child(footer),
    )
}

fn avatar_picker(avatar: Signal<String>) -> impl IntoElement {
    radio_group()
        .accessibility_label(move || Some(tr("Avatar", "头像").into()))
        .flex_row()
        .items_center()
        .gap_3()
        .children(
            [
                ("bunny", "Bunny", "小兔"),
                ("bear", "Bear", "小熊"),
                ("frog", "Frog", "青蛙"),
            ]
            .into_iter()
            .map(move |(id, en, zh)| {
                let checked = move || avatar.with(|current| current == id);
                radio()
                    .test_id(&format!("bot-avatar-{id}"))
                    .accessibility_label(move || {
                        Some(format!("{}: {}", tr("Avatar", "头像"), tr(en, zh)).into())
                    })
                    .checked(checked)
                    .on_change(move |next: &bool| {
                        if *next {
                            avatar.set(id.to_owned());
                        }
                    })
                    .size(px(46.0))
                    .items_center()
                    .justify_center()
                    .rounded(px(14.0))
                    .border_curve(BorderCurve::Continuous)
                    .border_2()
                    .border_color(move || {
                        if checked() {
                            theme().ring
                        } else {
                            AdaptiveColor::TRANSPARENT
                        }
                    })
                    .hover(|s| s.bg(move || theme().muted))
                    .active(|s| s.opacity(0.7))
                    .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                    .transition_colors()
                    .duration(feedback_ms)
                    .child(avatar_view(id, 38.0))
            }),
        )
}

fn doc_field(
    id: &'static str,
    filename: &'static str,
    value: Signal<String>,
    placeholder: impl Fn() -> String + 'static,
) -> impl IntoElement {
    let count = computed(move || value.with(|text| text.chars().count()));
    let too_long = move || count.get() > BOT_DOC_MAX_CHARS;
    let expanded = signal(false);
    view()
        .w_full()
        .gap_1()
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_3()
                .child(
                    view()
                        .w(px(120.0))
                        .gap_1()
                        .child(
                            text(filename)
                                .font_family("monospace")
                                .text_size(px(13.0))
                                .text_color(move || theme().muted_foreground),
                        )
                        .child(
                            text(move || format!("{} / {BOT_DOC_MAX_CHARS}", count.get()))
                                .test_id(&format!("{id}-count"))
                                .text_xs()
                                .tabular_nums()
                                .text_color(move || theme().muted_foreground)
                                .style_when(too_long, |s| s.hidden()),
                        ),
                )
                .child(
                    editor::input(id, move || filename.to_owned())
                        .multiline(true)
                        .value(value)
                        .placeholder(placeholder)
                        .basis(px(224.0))
                        .flex_grow(1.0)
                        .flex_shrink(1.0)
                        .py_2()
                        .h(move || px(if expanded.get() { 140.0 } else { 48.0 }))
                        .on_focus(move || expanded.set(true))
                        .on_blur(move || expanded.set(false))
                        .on_change(move |next: &str| value.set(next.to_owned())),
                ),
        )
        .child(when(too_long, move || {
            text(move || {
                format!(
                    "{} / {BOT_DOC_MAX_CHARS} — {}",
                    count.get(),
                    tr(
                        "Only the first 16,000 characters are sent.",
                        "仅发送前 16,000 个字符。"
                    )
                )
            })
            .test_id(&format!("{id}-count"))
            .role(AccessibilityRole::Alert)
            .text_xs()
            .text_color(move || theme().destructive)
        }))
}

fn confirm_delete_bot(store: Store, id: BotId) {
    let name = store.bot(id).map(|bot| bot.name).unwrap_or_default();
    spawn(async move {
        let answer = nsh_core::element::dialog(AlertDialogRequest {
            id: 0,
            title: Some(if crate::i18n::chinese() { format!("删除“{name}”？") } else { format!("Delete {name}?") }),
            message: Some(tr("This removes the bot’s chats and home files, including its persona and saved memory.", "这将删除 Bot 的会话与主目录文件，包括人格和已保存的记忆。")),
            buttons: vec![DialogButton { text: tr("Cancel", "取消"), style: DialogButtonStyle::Cancel },
                DialogButton { text: tr("Delete", "删除"), style: DialogButtonStyle::Destructive }],
            cancelable: true, sheet: false, input: None,
        }).await;
        if answer.index == 1 {
            store.delete_bot(id);
        }
    });
}
