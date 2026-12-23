//! Sidebar Bots section: one row per bot opening its single Home chat.

use super::icons::{SETTINGS_ICON, icon_sized, icon_tooltip};
use super::{section_action_button, section_header};
use super::session::format_relative_time;

use nsh_base::theme;
use nsh_base::{button, tooltip};
use nsh_core::prelude::*;

use crate::i18n::tr;
use crate::state::{Bot, BotId, SessionStatus, Store};

const BOT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="8" width="16" height="12" rx="3"/><path d="M12 8V4"/><circle cx="12" cy="3" r="1"/><circle cx="9" cy="14" r="1.2" fill="currentColor"/><circle cx="15" cy="14" r="1.2" fill="currentColor"/></svg>"#;

pub(super) fn bot_matches_query(store: Store, bot: &Bot, query: &str) -> bool {
    bot.name.to_lowercase().contains(query)
        || bot.summary.to_lowercase().contains(query)
        || store.bot_sessions(bot.id).iter().any(|chat| {
            chat.entry
                .model
                .meta
                .with_untracked(|meta| meta.title.to_lowercase().contains(query))
        })
}

pub(super) fn bots_section(store: Store, query: Signal<String>) -> impl IntoElement {
    let filtered = computed(move || {
        let q = query.get().trim().to_lowercase();
        let mut bots = store.bots_signal().get();
        if !q.is_empty() {
            bots.retain(|bot| bot_matches_query(store, bot, &q));
        }
        bots
    });
    view()
        .test_id("bots-section")
        .w_full()
        .flex_col()
        .pt(px(2.0))
        .child(section_header(
            move || tr("Bots", "Bot").to_owned(),
            section_action_button(
                "bot-new",
                "New Bot",
                "新建 Bot",
                move || store.open_new_bot(),
            ),
        ))
        .child(each(
            filtered,
            |bot: &Bot| bot.id,
            move |bot, _| {
                let id = bot.with_untracked(|bot| bot.id);
                bot_block(store, bot, id)
            },
        ))
}

fn bot_block(store: Store, bot: ReadSignal<Bot>, id: BotId) -> impl IntoElement {
    let selected = move || {
        let Some(index) = store.active_workspace_index_signal().get() else {
            return false;
        };
        let workspaces = store.workspaces_signal().get();
        let Some(workspace) = workspaces.get(index) else {
            return false;
        };
        let Some(active) = workspace.active.get() else {
            return false;
        };
        workspace.sessions.get().iter().any(|entry| {
            let meta = entry.model.meta.get();
            entry.id == active && meta.bot_id == Some(id) && meta.bot_home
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

    view()
        .w_full()
        .px(px(8.0))
        .py(px(2.0))
        .flex_col()
        .child(
            view()
                .group()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .px(px(4.0))
                .rounded(px(12.0))
                .border_curve(BorderCurve::Continuous)
                .bg(move || {
                    if selected() {
                        theme().sidebar_foreground.opacity(0.09)
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .hover(|s| s.bg(move || theme().sidebar_foreground.opacity(0.08)))
                .transition_colors()
                .opacity(move || if enabled() { 1.0_f32 } else { 0.6_f32 })
                .child(
                    button()
                        .test_id(&format!("bot-row-{id}"))
                        .accessibility_label(move || Some(SharedString::from(name())))
                        .flex_1()
                        .min_w(px(0.0))
                        .h(px(36.0))
                        .flex_row()
                        .items_center()
                        .gap(px(9.0))
                        .px(px(8.0))
                        .cursor_pointer()
                        .active(|s| s.opacity(0.7))
                        .on_press(move || {
                            if !store.open_bot(id) {
                                store.open_bot_settings(id);
                            }
                        })
                        .child(
                            view()
                                .flex_none()
                                .text_color(move || theme().sidebar_foreground)
                                .child(icon_sized(BOT_ICON, 15.0)),
                        )
                        .child(
                            text(name)
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || theme().sidebar_foreground.opacity(0.9))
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
                                    .bg(move || theme().sidebar_foreground.opacity(0.08))
                                    .child(
                                        text(move || tr("Off", "停用"))
                                            .text_size(px(9.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(move || theme().muted_foreground),
                                    )
                            },
                        ))
                        .child(dynamic(move || match activity.get().0 {
                            2 => view()
                                .flex_none()
                                .w(px(6.0))
                                .h(px(6.0))
                                .rounded_full()
                                .bg(move || theme().primary)
                                .into_element(),
                            1 => view()
                                .flex_none()
                                .w(px(6.0))
                                .h(px(6.0))
                                .rounded_full()
                                .bg(move || theme().muted_foreground.opacity(0.7))
                                .into_element(),
                            _ => view().into_element(),
                        }))
                        .child(
                            text(move || format_relative_time(activity.get().1))
                                .flex_none()
                                .text_size(px(10.5))
                                .text_color(move || theme().muted_foreground),
                        ),
                )
                .child(
                    button()
                        .test_id(&format!("bot-settings-{id}"))
                        .accessibility_label(move || {
                            Some(SharedString::from(format!(
                                "{} {}",
                                tr("Bot settings for", "Bot 设置："),
                                name()
                            )))
                        })
                        .w(px(26.0))
                        .h(px(26.0))
                        .rounded(px(8.0))
                        .items_center()
                        .justify_center()
                        .opacity(0.0)
                        .group_hover(|s| s.opacity(1.0))
                        .group_focus_within(|s| s.opacity(1.0))
                        .transition_opacity()
                        .hover(|s| s.bg(move || theme().sidebar_foreground.opacity(0.08)))
                        .active(|s| s.opacity(0.6))
                        .cursor_pointer()
                        .tooltip(tooltip().child(icon_tooltip(move || {
                            tr("Bot settings", "Bot 设置").to_owned()
                        })))
                        .on_press(move || store.open_bot_settings(id))
                        .child(
                            view()
                                .text_color(move || theme().muted_foreground)
                                .child(icon_sized(SETTINGS_ICON, 14.0)),
                        ),
                ),
        )
}
