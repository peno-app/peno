//! Bots directory: one row per bot opening its single Home chat.

use super::icons::{SETTINGS_ICON, icon_sized, icon_tooltip};
use super::session::format_relative_time;
use super::{
    Directory, section_header, sidebar_search_empty, sidebar_workspace_drop_preview_layer,
};
use crate::ui::bot_avatars::avatar_view;

use nsh_base::tooltip;
use nsh_core::prelude::*;

use crate::i18n::tr;
use crate::state::{Bot, BotId, SessionStatus, Store};
use crate::ui::controls::{ControlSize, IconButton, IconButtonTone, RowButton, RowTone};

fn bot_matches_query(store: Store, bot: &Bot, query: &str) -> bool {
    bot.name.to_lowercase().contains(query)
        || bot.summary.to_lowercase().contains(query)
        || store.bot_sessions(bot.id).iter().any(|chat| {
            chat.entry
                .model
                .meta
                .with(|meta| meta.title.to_lowercase().contains(query))
        })
}

pub(super) fn directory_list(store: Store, query: Signal<String>) -> impl IntoElement {
    let search = computed(move || query.with(|q| q.trim().to_lowercase()));
    let filtered = computed(move || {
        let mut bots = store.bots_signal().get();
        let q = search.get();
        if !q.is_empty() {
            bots.retain(|bot| bot_matches_query(store, bot, &q));
        }
        bots
    });
    scroll()
        .test_id("bots-section")
        .flex_1()
        .w_full()
        .child(when(
            move || !search.with(String::is_empty),
            move || {
                when(
                    move || filtered.with(Vec::is_empty),
                    move || sidebar_search_empty(query, Directory::Bots),
                )
                .otherwise(move || {
                    section_header(
                        move || crate::i18n::search_result_count(filtered.with(Vec::len)),
                        view(),
                    )
                })
            },
        ))
        .child(each(
            filtered,
            |bot: &Bot| bot.id,
            move |bot, _| {
                let id = bot.with_untracked(|bot| bot.id);
                bot_block(store, bot, id)
            },
        ))
        .child(sidebar_workspace_drop_preview_layer(store))
}

fn bot_block(store: Store, bot: ReadSignal<Bot>, id: BotId) -> impl IntoElement {
    let selected = move || {
        store.active_session().is_some_and(|session| {
            session
                .meta
                .with(|meta| meta.bot_id == Some(id) && meta.bot_home)
        })
    };
    // (status code: 2 attention, 1 running, 0 idle, last activity)
    let activity = computed(move || {
        let mut attention = false;
        let mut running = false;
        let mut updated_at = 0_u64;
        for workspace in store.workspaces_signal().get() {
            for entry in workspace.sessions.get() {
                let meta = entry.model.meta.get();
                if meta.bot_id != Some(id) || !meta.bot_home || meta.archived {
                    continue;
                }
                updated_at = updated_at.max(meta.updated_at);
                if entry.model.attention.get()
                    || matches!(meta.status, SessionStatus::WaitingPermission)
                {
                    attention = true;
                } else if matches!(meta.status, SessionStatus::Running) {
                    running = true;
                }
            }
        }
        let status = if attention {
            2_u8
        } else if running {
            1_u8
        } else {
            0_u8
        };
        (status, updated_at)
    });
    let name = move || bot.with(|bot| bot.name.clone());
    let enabled = move || bot.with(|bot| bot.enabled);

    view().w_full().px(px(16.0)).py(px(3.0)).flex_col().child(
        view()
            .opacity(move || if enabled() { 1.0_f32 } else { 0.6_f32 })
            .child(
                RowButton::new(name)
                    .test_id(format!("bot-row-{id}"))
                    .tone(RowTone::Sidebar)
                    .size(ControlSize::Lg)
                    .selected(selected)
                    .on_press(move || {
                        spawn(async move {
                            if !store.open_bot(id).await {
                                store.open_bot_settings(id);
                            }
                        });
                    })
                    .child(dynamic(move || {
                        let avatar = bot.with(|bot| bot.avatar_id().to_owned());
                        avatar_view(&avatar, 26.0).into_element()
                    }))
                    .child(
                        text(name)
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(14.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(move || nsh_base::theme().sidebar_foreground.opacity(0.9))
                            .truncate(),
                    )
                    .child(when(
                        move || !enabled(),
                        move || {
                            view()
                                .flex_none()
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(5.0))
                                .bg(move || nsh_base::theme().sidebar_foreground.opacity(0.08))
                                .child(
                                    text(move || tr("Off", "停用"))
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(move || nsh_base::theme().muted_foreground),
                                )
                        },
                    ))
                    .child(dynamic(move || match activity.get().0 {
                        2 => view()
                            .flex_none()
                            .w(px(6.0))
                            .h(px(6.0))
                            .rounded_full()
                            .bg(crate::ui::theme::brand_accent)
                            .into_element(),
                        1 => view()
                            .flex_none()
                            .w(px(6.0))
                            .h(px(6.0))
                            .rounded_full()
                            .bg(move || nsh_base::theme().muted_foreground.opacity(0.7))
                            .into_element(),
                        _ => view().into_element(),
                    }))
                    .child(
                        text(move || format_relative_time(activity.get().1))
                            .flex_none()
                            .text_size(px(12.0))
                            .text_color(move || nsh_base::theme().muted_foreground),
                    )
                    .child(
                        view()
                            .flex_none()
                            .tooltip(tooltip().child(icon_tooltip(move || {
                                tr("Bot settings", "Bot 设置").to_owned()
                            })))
                            .child(
                                IconButton::new(
                                    format!("bot-settings-{id}"),
                                    move || {
                                        format!(
                                            "{} {}",
                                            tr("Bot settings for", "Bot 设置："),
                                            name()
                                        )
                                    },
                                    icon_sized(SETTINGS_ICON, 14.0),
                                )
                                .size(ControlSize::Sm)
                                .tone(IconButtonTone::Sidebar)
                                .on_press(move || store.open_bot_settings(id))
                                .into_element(),
                            ),
                    )
                    .into_element(),
            ),
    )
}
