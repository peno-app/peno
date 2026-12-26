//! Mobile sharing settings: relay endpoint, session invitations, and LAN access.
use nsh_base::theme;
use nsh_core::{element::input, prelude::*};

use super::{section_description, settings_card, switch_control};
use crate::i18n::tr;

pub(super) fn panel(store: crate::state::Store, share: super::Share) -> impl IntoElement {
    let address = share.address;
    view().gap(px(18.0))
        .child(section_description(
            "Use the same relay on both devices, or leave the relay address blank when LAN access is on for LAN-only pairing. The relay address is embedded in the invitation and is not shown on the phone.",
            "两端使用同一个中继；开启局域网访问后也可将中继地址留空，仅通过局域网配对。中继地址会包含在邀请中，手机端不会显示。"))
        .child(settings_card(view().p(px(18.0)).gap(px(14.0))
            .child(text(move || tr("Relay address", "中继地址")).font_weight(FontWeight::MEDIUM))
            .child(input().test_id("desktop-relay-url").label(move || tr("Relay address", "中继地址"))
                .value(move || address.get()).readonly(move || share.busy()).auto_correct(false).auto_capitalize(AutoCapitalize::None)
                .font_family("monospace").text_size(px(13.0)).text_color(move || theme().foreground)
                .h(px(38.0)).px(px(12.0)).rounded(px(9.0)).bg(move || theme().background)
                .border_1().border_color(move || theme().border).focus(|s| s.border_color(move || crate::ui::theme::accent_line()))
                .on_change(move |s: &str| { address.set(s.to_owned()); }))))
        .child(share.card(store))
        .child(lan_access_card(store))
        .child(keep_awake_card(store))
}

fn lan_access_card(store: crate::state::Store) -> impl IntoElement {
    let enabled = move || store.lan_access_signal().get();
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
                        text(move || tr("LAN access", "局域网访问"))
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().card_foreground),
                    )
                    .child(
                        text(move || {
                            tr(
                                "Off by default. Lets paired phones connect directly on this network and advertises the host via mDNS while on. Invitations include local endpoints; leave the relay address blank to pair LAN-only.",
                                "默认关闭。开启后允许已配对手机在当前局域网直连，并在开启期间通过 mDNS 广播主机。邀请会包含本地地址；中继地址留空则仅通过局域网配对。",
                            )
                        })
                        .text_size(px(12.5))
                        .text_color(move || theme().muted_foreground),
                    ),
            )
            .child(
                switch_control(
                    "setting-lan-access",
                    enabled,
                    move |next: &bool| store.set_lan_access(*next),
                    move || {
                        Some(SharedString::from(format!(
                            "{}: {}",
                            tr("LAN access", "局域网访问"),
                            if enabled() { tr("On", "已开启") } else { tr("Off", "已关闭") }
                        )))
                    },
                )
                .flex_none(),
            ),
    )
}

fn keep_awake_card(store: crate::state::Store) -> impl IntoElement {
    let enabled = move || store.prevent_sleep_signal().get();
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
                        text(move || tr("Keep computer awake", "保持电脑唤醒"))
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().card_foreground),
                    )
                    .child(
                        text(move || {
                            tr(
                                "Prevents idle sleep so remote control from your phone keeps working. The screen can still turn off and lock; keep the laptop lid open.",
                                "防止电脑空闲休眠，保证手机远程控制可用；屏幕仍可熄灭并锁定；笔记本请保持开盖。",
                            )
                        })
                        .text_size(px(12.5))
                        .text_color(move || theme().muted_foreground),
                    ),
            )
            .child(
                switch_control(
                    "setting-prevent-sleep",
                    enabled,
                    move |next: &bool| store.set_prevent_sleep(*next),
                    move || {
                        Some(SharedString::from(format!(
                            "{}: {}",
                            tr("Keep computer awake", "保持电脑唤醒"),
                            if enabled() { tr("On", "已开启") } else { tr("Off", "已关闭") }
                        )))
                    },
                )
                .flex_none(),
            ),
    )
}
