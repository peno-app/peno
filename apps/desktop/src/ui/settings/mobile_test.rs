//! Disposable host for the phone's relay check. No workspace or agent access.
use nsh_base::theme;
use nsh_core::{element::input, prelude::*};
use relay_probe::Failure;
use tokio::sync::oneshot;

use super::{panel_button, section_header, settings_card};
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
                "Waiting for phone · Keep this tab open. Invitation expires in 5 minutes.",
                "等待手机连接 · 请保持此页打开，邀请 5 分钟内有效。",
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

pub(super) fn panel() -> impl IntoElement {
    let owner = Owner::current();
    let address = signal(relay_probe::DEFAULT_URL.to_owned());
    let state = signal(State::Idle);
    let cancel = stored(None::<oneshot::Sender<()>>);
    let busy = move || state.with(State::busy);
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
                    relay_probe::host(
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
        .child(section_header("Mobile test", "手机联测",
            "Use the same relay on both devices. Only test packets are exchanged, never sessions or commands.",
            "两端使用同一个中继，仅收发测试包，不传输会话或命令。"))
        .child(settings_card(view().p(px(18.0)).gap(px(14.0))
            .child(text(move || tr("Relay address", "中继地址")).font_weight(FontWeight::MEDIUM))
            .child(input().test_id("desktop-relay-url").label(move || tr("Relay address", "中继地址"))
                .value(move || address.get()).readonly(busy).auto_correct(false).auto_capitalize(AutoCapitalize::None)
                .font_family("monospace").text_size(px(13.0)).text_color(move || theme().foreground)
                .h(px(38.0)).px(px(12.0)).rounded(px(9.0)).bg(move || theme().background)
                .border_1().border_color(move || theme().border).focus(|s| s.border_color(move || theme().primary))
                .on_change(move |s: &str| { address.set(s.to_owned()); state.set(State::Idle); })
                .on_submit(move |_: &str| start()))
            .child(text(move || state.with(State::message)).test_id("desktop-probe-status")
                .text_size(px(13.0)).text_color(move || theme().foreground))
            .child(when(move || matches!(state.get(), State::Waiting(_)), move || {
                text(move || match state.get() { State::Waiting(s) => s, _ => String::new() })
                    .test_id("desktop-invitation").selectable(true).font_family("monospace")
                    .text_size(px(12.0)).text_color(move || theme().muted_foreground)
            }))
            .child(view().flex_row().gap(px(10.0))
                .child(when(move || !busy(), move || panel_button("Start test", "开始测试", "desktop-probe-start", true, start)))
                .child(when(move || matches!(state.get(), State::Waiting(_)), move || {
                    panel_button("Copy invitation", "复制邀请", "desktop-probe-copy", true, move || {
                        if let State::Waiting(value) = state.get() { let _ = set_clipboard_text(value); }
                    })
                }))
                .child(when(busy, move || panel_button("Cancel", "取消", "desktop-probe-stop", false, stop))))))
}
