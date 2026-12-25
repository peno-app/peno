//! Disposable host for the phone's relay check. No workspace or agent access.
use nsh_base::theme;
use nsh_core::{element::input, prelude::*};
use peno_relay_probe::Failure;
use tokio::sync::oneshot;

use super::{
    Button, ButtonTone, ControlSize, RowButton, qr, section_description, settings_card,
    switch_control,
};
use crate::i18n::tr;

#[derive(Clone, PartialEq)]
enum State {
    Idle,
    Connecting,
    Waiting(String),
    Finished(Result<(), Failure>),
}

impl State {
    fn busy(&self) -> bool {
        matches!(self, Self::Connecting | Self::Waiting(_))
    }

    fn message(&self) -> String {
        match self {
            Self::Idle => tr(
                "Start here, then paste the invitation into Mobile → Desktop test.",
                "点击开始，在手机端选择「桌面联测」并粘贴邀请。",
            ),
            Self::Connecting => tr("Connecting to relay…", "正在连接中继…"),
            Self::Waiting(_) => tr(
                "Waiting for phone · Scan the QR code with Camera, or paste the invitation into Mobile → Desktop test. Keep this tab open; invitation expires in 5 minutes.",
                "等待手机连接 · 用相机扫描二维码，或将邀请粘贴到手机「桌面联测」。请保持此页打开，邀请 5 分钟内有效。",
            ),
            Self::Finished(Ok(())) => tr("Phone round trip passed", "手机往返测试通过"),
            Self::Finished(Err(Failure::Cancelled)) => tr("Test cancelled", "测试已取消"),
            Self::Finished(Err(Failure::Timeout)) => tr(
                "Test timed out. Start again for a new invitation.",
                "测试超时，请重新开始以生成新邀请。",
            ),
            Self::Finished(Err(Failure::RateLimited)) => tr(
                "Rate limited. Retry in one minute.",
                "中继已限流，请一分钟后重试。",
            ),
            Self::Finished(Err(Failure::Address)) => tr(
                "Use wss://host/v1/ws, or ws:// for local testing only.",
                "请使用 wss://主机/v1/ws，ws:// 仅限本机调试。",
            ),
            Self::Finished(Err(Failure::Transport | Failure::Tls)) => tr(
                "Connection failed. Check relay address and certificate.",
                "连接失败，请检查中继地址和证书。",
            ),
            Self::Finished(Err(_)) => tr(
                "Test failed. Check the peer and start again.",
                "测试失败，请检查手机端后重试。",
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
        state.set(State::Connecting);
        owner.run(|| {
            spawn(async move {
                // Only the transport outlives tab teardown, to revoke its test identity.
                let (ready, invitation) = oneshot::channel();
                let task = tokio::spawn(async move {
                    peno_relay_probe::host(
                        &url,
                        |value| {
                            let _ = ready.send(value);
                        },
                        rx,
                    )
                    .await
                });
                if let Ok(value) = invitation.await {
                    state.set(State::Waiting(value));
                }
                let result = task.await.unwrap_or(Err(Failure::Transport));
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
            "Use the same relay on both devices. Share one workspace, or run a connection test only.",
            "两端使用同一个中继。可以共享一个工作区的会话，或仅测试连接。"))
        .child(settings_card(view().p(px(18.0)).gap(px(14.0))
            .child(text(move || tr("Relay address", "中继地址")).font_weight(FontWeight::MEDIUM))
            .child(input().test_id("desktop-relay-url").label(move || tr("Relay address", "中继地址"))
                .value(move || address.get()).readonly(move || busy() || share.busy()).auto_correct(false).auto_capitalize(AutoCapitalize::None)
                .font_family("monospace").text_size(px(13.0)).text_color(move || theme().foreground)
                .h(px(38.0)).px(px(12.0)).rounded(px(9.0)).bg(move || theme().background)
                .border_1().border_color(move || theme().border).focus(|s| s.border_color(move || theme().primary))
                .on_change(move |s: &str| { address.set(s.to_owned()); state.set(State::Idle); }))))
        .child(when(move || !busy(), move || share.card(store)))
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
            .child(text(move || tr("Connection test only · No sessions", "仅测试连接 · 不共享会话")).font_weight(FontWeight::MEDIUM))
            .child(text(move || state.with(State::message)).test_id("desktop-probe-status")
                .text_size(px(13.0)).text_color(move || theme().foreground))
            .child(when(move || matches!(state.get(), State::Waiting(_)), move || {
                let ticket = match state.get() { State::Waiting(ticket) => ticket, _ => String::new() };
                qr::panel(
                    &address.get(), &ticket, "desktop-probe-qr",
                    "Open the camera app on your phone and scan this code to run the test.",
                    "用手机系统相机扫描二维码，直接打开 App 联测。",
                )
            }))
            .child(when(move || matches!(state.get(), State::Waiting(_)), move || {
                text(move || match state.get() { State::Waiting(s) => s, _ => String::new() })
                    .test_id("desktop-invitation").selectable(true).font_family("monospace")
                    .text_size(px(12.0)).text_color(move || theme().muted_foreground)
            }))
            .child(view().flex_row().gap(px(10.0))
                .child(when(move || !busy(), move || Button::tr("Start test", "开始测试")
                    .size(ControlSize::Md).tone(ButtonTone::Primary).test_id("desktop-probe-start").on_press(start).into_element()))
                .child(when(move || matches!(state.get(), State::Waiting(_)), move || {
                    Button::tr("Copy invitation", "复制邀请").size(ControlSize::Md).tone(ButtonTone::Primary).test_id("desktop-probe-copy").on_press(move || {
                        if let State::Waiting(value) = state.get() { drop(set_clipboard_text(value)); }
                    }).into_element()
                }))
                .child(when(busy, move || Button::tr("Cancel", "取消").size(ControlSize::Md).test_id("desktop-probe-stop").on_press(stop).into_element())))))))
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
