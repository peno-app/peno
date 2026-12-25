//! Disposable relay self-test. Ephemeral devices exchange random packets only.
use nsh_base::theme;
use nsh_core::{element::input, prelude::*};
use peno_link::Failure;
use tokio::sync::oneshot;

use super::{
    Button, ButtonTone, ControlSize, RowButton, section_description, settings_card, switch_control,
};
use crate::i18n::tr;

#[derive(Clone, PartialEq)]
enum State {
    Idle,
    Running,
    Finished(Result<(), Failure>),
}

impl State {
    fn busy(&self) -> bool {
        matches!(self, Self::Running)
    }

    fn message(&self) -> String {
        match self {
            Self::Idle => tr(
                "Runs a disposable Link v2 pair and encrypted round trip through this relay. No workspace or agent access.",
                "通过当前中继运行一次临时的 Link v2 配对与加密往返测试，不访问工作区或智能体。",
            ),
            Self::Running => tr("Testing relay round trip…", "正在测试中继往返…"),
            Self::Finished(Ok(())) => tr("Relay round trip passed", "中继往返测试通过"),
            Self::Finished(Err(Failure::Cancelled)) => tr("Test cancelled", "测试已取消"),
            Self::Finished(Err(Failure::Timeout)) => tr(
                "Test timed out. Check your network and retry.",
                "测试超时，请检查网络后重试。",
            ),
            Self::Finished(Err(Failure::RateLimited)) => tr(
                "Rate limited. Retry in one minute.",
                "中继已限流，请稍后重试。",
            ),
            Self::Finished(Err(Failure::Address)) => tr(
                "Use wss://host/v2/ws, or ws:// for local testing only.",
                "请使用 wss://主机/v2/ws，ws:// 仅限本机调试。",
            ),
            Self::Finished(Err(Failure::Transport | Failure::Tls)) => tr(
                "Connection failed. Check relay address and certificate.",
                "连接失败，请检查中继地址和证书。",
            ),
            Self::Finished(Err(Failure::Invitation | Failure::Rejected)) => tr(
                "Relay rejected the test devices. Check the relay configuration.",
                "中继拒绝了测试设备，请检查中继配置。",
            ),
            Self::Finished(Err(_)) => tr(
                "Test failed. Check that the relay supports Link v2 and retry.",
                "测试失败，请确认中继支持 Link v2 后重试。",
            ),
        }
    }
}

pub(super) fn panel(store: crate::state::Store, share: super::Share) -> impl IntoElement {
    let owner = Owner::current();
    let address = share.address;
    let diagnostics = signal(false);
    let state = signal(State::Idle);
    let cancel = stored(None::<oneshot::Sender<()>>);
    let busy = move || diagnostics.get() && state.with(State::busy);
    let start = move || {
        if busy() {
            return;
        }
        let url = address.get();
        let (tx, rx) = oneshot::channel();
        cancel.replace(Some(tx));
        state.set(State::Running);
        owner.run(|| {
            spawn(async move {
                let result = peno_link::probe::run(&url, |_| {}, rx).await;
                cancel.replace(None);
                state.set(State::Finished(result));
            });
        });
    };
    let stop = move || {
        if let Some(tx) = cancel.replace(None) {
            let _ = tx.send(());
        }
    };
    view().gap(px(18.0))
        .child(section_description(
            "Use the same relay on both devices, or leave the relay address blank when LAN access is on for LAN-only pairing. Share one workspace, or run a disposable relay self-test.",
            "两端使用同一个中继；开启局域网访问后也可将中继地址留空，仅通过局域网配对。可以共享一个工作区的会话，或运行一次临时的中继自测。"))
        .child(settings_card(view().p(px(18.0)).gap(px(14.0))
            .child(text(move || tr("Relay address", "中继地址")).font_weight(FontWeight::MEDIUM))
            .child(input().test_id("desktop-relay-url").label(move || tr("Relay address", "中继地址"))
                .value(move || address.get()).readonly(move || busy() || share.busy()).auto_correct(false).auto_capitalize(AutoCapitalize::None)
                .font_family("monospace").text_size(px(13.0)).text_color(move || theme().foreground)
                .h(px(38.0)).px(px(12.0)).rounded(px(9.0)).bg(move || theme().background)
                .border_1().border_color(move || theme().border).focus(|s| s.border_color(move || theme().primary))
                .on_change(move |s: &str| { address.set(s.to_owned()); state.set(State::Idle); }))))
        .child(when(move || !busy(), move || share.card(store)))
        .child(lan_access_card(store))
        .child(keep_awake_card(store))
        .child(when(move || !share.busy(), move || nsh_base::collapsible()
            .open(diagnostics)
            .child(RowButton::new(move || if diagnostics.get() {
                tr("Hide diagnostics", "收起连接诊断").to_owned()
            } else {
                tr("Connection diagnostics only · No session access", "连接诊断 · 仅测试网络，不共享会话").to_owned()
            })
                .test_id("desktop-diagnostics")
                .size(ControlSize::Md)
                .expanded(move || diagnostics.get())
                .centered()
                .on_press(move || { if busy() { stop(); } diagnostics.update(|open| *open = !*open); })
                .child(text(move || if diagnostics.get() { tr("Hide diagnostics", "收起连接诊断") } else { tr("Connection diagnostics only · No session access", "连接诊断 · 仅测试网络，不共享会话") })
                    .text_size(px(13.)).text_color(move || theme().muted_foreground))
                .into_element())
            .content(settings_card(view().p(px(18.0)).gap(px(12.0))
            .child(text(move || tr("Disposable relay self-test · No sessions", "临时中继自测 · 不共享会话")).font_weight(FontWeight::MEDIUM))
            .child(text(move || state.with(State::message)).test_id("desktop-probe-status")
                .text_size(px(13.0)).text_color(move || theme().foreground))
            .child(view().flex_row().gap(px(10.0))
                .child(when(move || !busy(), move || Button::tr("Start test", "开始测试")
                    .size(ControlSize::Md).tone(ButtonTone::Primary).test_id("desktop-probe-start").on_press(start).into_element()))
                .child(when(busy, move || Button::tr("Cancel", "取消").size(ControlSize::Md).test_id("desktop-probe-stop").on_press(stop).into_element())))))))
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
