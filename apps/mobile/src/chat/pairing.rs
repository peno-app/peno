use super::*;

impl Chat {
    pub(super) fn pairing(self, routes: Signal<Vec<Route>>) -> impl IntoElement {
        let idle = move || self.phase.get() == Phase::Offline;
        let resuming = move || self.phase.get() == Phase::Reconnecting;
        scroll()
            .flex_1()
            .w_full()
            .keyboard_taps(KeyboardTaps::Handled)
            .keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
            .child(
                view()
                    .w_full()
                    .px(px(20.))
                    .pt(px(14.))
                    .pb(px(20.))
                    .gap(px(16.))
                    .child(when(move || self.has_devices() && (idle() || resuming()), move || self.devices_button()))
                    .child(when(move || idle() && !resuming(), move || {
                        view().gap(px(14.))
                            .child(
                                text(move || tr(
                                    "Open a project on your computer. In Settings → Mobile test, create an invitation, then scan its QR code with your camera (or copy the link).",
                                    "在电脑上打开项目，前往「设置 → 手机联测」，生成邀请后用相机扫描二维码（或复制邀请链接）。",
                                ))
                                .text_size(px(15.))
                                .line_height(px(22.))
                                .text_color(MUTED),
                            )
                            .child(
                                view()
                                    .w_full()
                                    .rounded(px(22.))
                                    .bg(PANEL)
                                    .border_1()
                                    .border_color(MUTED.opacity(0.14))
                                    .p(px(16.))
                                    .gap(px(12.))
                                    .child(
                                        view()
                                            .gap(px(6.))
                                            .child(label(|| tr("Relay address", "中继地址")))
                                            .child(
                                                input()
                                                    .test_id("chat-relay")
                                                    .label(move || tr("Relay address", "中继地址"))
                                                    .value(move || self.address.get())
                                                    .on_change(move |s: &str| self.address.set(s.into()))
                                                    .keyboard_type(KeyboardType::Url)
                                                    .auto_capitalize(AutoCapitalize::None)
                                                    .auto_correct(false)
                                                    .h(px(48.))
                                                    .px(px(12.))
                                                    .rounded(px(14.))
                                                    .bg(PAPER)
                                                    .border_1()
                                                    .border_color(MUTED.opacity(0.16))
                                                    .focus(|s| s.border_color(BLUE))
                                                    .text_size(px(14.))
                                                    .font_family("monospace")
                                                    .text_color(INK),
                                            ),
                                    )
                                    .child(
                                        view()
                                            .gap(px(6.))
                                            .child(label(|| tr("Session invitation", "会话邀请")))
                                            .child(
                                                view()
                                                    .w_full()
                                                    .h(px(48.))
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(4.))
                                                    .pl(px(12.))
                                                    .pr(px(2.))
                                                    .rounded(px(14.))
                                                    .bg(PAPER)
                                                    .border_1()
                                                    .border_color(MUTED.opacity(0.16))
                                                    .child(
                                                        input()
                                                            .test_id("chat-invite")
                                                            .label(move || tr("Session invitation", "会话邀请"))
                                                            .placeholder(move || tr("Paste peno://pair?… from your desktop", "粘贴以 peno://pair? 开头的邀请"))
                                                            .auto_fill(AutoFill::Off)
                                                            .auto_correct(false)
                                                            .auto_capitalize(AutoCapitalize::None)
                                                            .max_length(256)
                                                            .value(move || self.invitation.get())
                                                            .on_change(move |s: &str| {
                                                                self.invitation.set(s.into());
                                                                self.error.set(String::new());
                                                            })
                                                            .on_submit(move |_: &str| self.connect())
                                                            .flex_1()
                                                            .min_w(px(0.))
                                                            .h(px(44.))
                                                            .text_color(INK)
                                                            .text_size(px(15.)),
                                                    )
                                                    .child(
                                                        button()
                                                            .test_id("chat-paste")
                                                            .h(px(44.))
                                                            .px(px(10.))
                                                            .rounded(px(11.))
                                                            .items_center()
                                                            .justify_center()
                                                            .bg(BLUE.opacity(0.10))
                                                            .active(|s| s.opacity(0.65))
                                                            .on_press(move || {
                                                                let answer = clipboard_text();
                                                                self.owner.run(|| { spawn(async move {
                                                                    let pasted = answer.await;
                                                                    if !idle() { return; }
                                                                    if probe::Invite::parse(&pasted).is_ok() {
                                                                        self.invitation.set(pasted.trim().to_owned());
                                                                        self.error.set(String::new());
                                                                    } else {
                                                                        self.invitation.set(String::new());
                                                                        self.error.set(crate::i18n::invitation_error(&pasted).into());
                                                                    }
                                                                }); });
                                                            })
                                                            .child(
                                                                text(|| tr("Paste", "粘贴"))
                                                                    .text_size(px(13.))
                                                                    .font_weight(FontWeight::SEMIBOLD)
                                                                    .text_color(BLUE),
                                                            ),
                                                    ),
                                            ),
                                    ),
                            )
                            .child(action("chat-connect", || tr("Connect", "连接"), move || self.connect()))
                            .child(self.error_view())
                            .child(
                                view().w_full().items_center().child(link(
                                    "show-diagnostics",
                                    || tr("Test connection only", "仅测试连接"),
                                    move || {
                                        self.invitation.set(String::new());
                                        open_diagnostics(routes);
                                    },
                                )),
                            )
                    }))
                    .child(when(move || !idle() && resuming(), move || {
                        let state = computed(move || {
                            self.reconnect
                                .get()
                                .unwrap_or_else(ReconnectState::initial)
                        });
                        let direct_only = move || {
                            self.saved.with(|saved| {
                                saved
                                    .as_ref()
                                    .is_some_and(|credentials| credentials.url.is_empty())
                            })
                        };
                        view()
                            .w_full()
                            .rounded(px(22.))
                            .bg(PANEL)
                            .border_1()
                            .border_color(MUTED.opacity(0.14))
                            .p(px(20.))
                            .gap(px(10.))
                            .child(
                                text(move || match self.phase.get() {
                                    Phase::Reconnecting => tr("Reconnecting to your desktop…", "正在重新连接桌面端…"),
                                    _ => tr("Connecting…", "正在连接…"),
                                })
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(17.))
                                .text_color(INK),
                            )
                            .child(
                                text(move || {
                                    let state = state.get();
                                    match state.last_error {
                                        Some(error) if direct_only() => {
                                            crate::i18n::direct_reconnect_reason(error, state.dropped)
                                        }
                                        Some(error) => reconnect_reason(error, state.dropped),
                                        None if direct_only() => tr(
                                            "Looking for this desktop on the local network…",
                                            "正在局域网内查找桌面端…",
                                        ),
                                        None => tr("Connecting to relay…", "正在连接中继…"),
                                    }
                                })
                                .test_id("chat-reconnect-reason")
                                .text_size(px(14.))
                                .line_height(px(20.))
                                .text_color(INK),
                            )
                            .child(
                                text(move || {
                                    let state = state.get();
                                    reconnect_progress(state.attempt, state.retry_ms)
                                })
                                .test_id("chat-reconnect-detail")
                                .text_size(px(12.))
                                .text_color(MUTED),
                            )
                            .child(
                                text(move || self.address.get())
                                    .font_family("monospace")
                                    .selectable(true)
                                    .text_size(px(11.5))
                                    .text_color(MUTED),
                            )
                            .child(
                                view()
                                    .w_full()
                                    .flex_row()
                                    .gap(px(8.))
                                    .child(
                                        button()
                                            .test_id("chat-retry-now")
                                            .flex_1()
                                            .h(px(44.))
                                            .rounded(px(12.))
                                            .items_center()
                                            .justify_center()
                                            .bg(BLUE.opacity(0.10))
                                            .disabled(move || state.get().retry_ms == 0)
                                            .active(|s| s.opacity(0.65))
                                            .on_press(move || self.retry_now())
                                            .child(
                                                text(|| tr("Retry now", "立即重试"))
                                                    .text_size(px(14.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(move || {
                                                        if state.get().retry_ms == 0 {
                                                            MUTED
                                                        } else {
                                                            BLUE
                                                        }
                                                    }),
                                            ),
                                    )
                                    .child(
                                        button()
                                            .test_id("chat-reconnect-diagnostics")
                                            .flex_1()
                                            .h(px(44.))
                                            .rounded(px(12.))
                                            .items_center()
                                            .justify_center()
                                            .bg(MUTED.opacity(0.10))
                                            .active(|s| s.opacity(0.65))
                                            .on_press(move || open_diagnostics(routes))
                                            .child(
                                                text(|| tr("Connection diagnostics", "连接诊断"))
                                                    .text_size(px(14.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(INK),
                                            ),
                                    ),
                            )
                            .child(label(|| tr(
                                "This pairing stays on this phone and reconnects automatically.",
                                "此配对保存在手机上，网络恢复后会自动重连。",
                            )))
                            .child(
                                collapsible()
                                    .open(self.diag_open)
                                    .reveal(true)
                                    .content(
                                        view()
                                            .w_full()
                                            .rounded(px(14.))
                                            .bg(PAPER)
                                            .p(px(12.))
                                            .gap(px(8.))
                                            .child(
                                                view()
                                                    .w_full()
                                                    .flex_row()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(
                                                        text(|| tr("Recent activity", "最近日志"))
                                                            .text_size(px(12.))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(INK),
                                                    )
                                                    .child(
                                                        button()
                                                            .test_id("chat-reconnect-copy-log")
                                                            .h(px(32.))
                                                            .px(px(8.))
                                                            .rounded(px(8.))
                                                            .items_center()
                                                            .justify_center()
                                                            .active(|s| s.opacity(0.6))
                                                            .on_press(move || self.copy_diag())
                                                            .child(
                                                                text(move || {
                                                                    if self.diag_copied.get() {
                                                                        tr("Copied", "已复制")
                                                                    } else {
                                                                        tr("Copy", "复制")
                                                                    }
                                                                })
                                                                .text_size(px(12.))
                                                                .font_weight(FontWeight::SEMIBOLD)
                                                                .text_color(BLUE),
                                                            ),
                                                    ),
                                            )
                                            .child(dynamic(move || {
                                                let entries = self.diag.get();
                                                if entries.is_empty() {
                                                    return view()
                                                        .child(
                                                            text(|| tr("No activity yet.", "暂无记录。"))
                                                                .text_size(px(11.5))
                                                                .text_color(MUTED),
                                                        )
                                                        .into_element();
                                                }
                                                view()
                                                    .w_full()
                                                    .gap(px(4.))
                                                    .children(entries.into_iter().map(|entry| {
                                                        text(format!(
                                                            "{}  {}",
                                                            entry.time,
                                                            entry.event.describe()
                                                        ))
                                                        .selectable(true)
                                                        .font_family("monospace")
                                                        .text_size(px(11.))
                                                        .line_height(px(16.))
                                                        .text_color(MUTED)
                                                    }))
                                                    .into_element()
                                            })),
                                    )
                                    .child(
                                        button()
                                            .test_id("chat-reconnect-log-toggle")
                                            .w_full()
                                            .h(px(40.))
                                            .rounded(px(10.))
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .expanded(move || Some(self.diag_open.get()))
                                            .active(|s| s.opacity(0.6))
                                            .on_press(move || {
                                                self.diag_open.update(|open| *open = !*open)
                                            })
                                            .child(
                                                text(move || {
                                                    if self.diag_open.get() {
                                                        tr("Hide recent activity", "收起最近日志")
                                                    } else {
                                                        tr("Show recent activity", "查看最近日志")
                                                    }
                                                })
                                                .text_size(px(13.))
                                                .text_color(BLUE),
                                            )
                                            .child(dynamic(move || {
                                                icon(
                                                    if self.diag_open.get() {
                                                        ICON_CHEVRON_DOWN
                                                    } else {
                                                        ICON_CHEVRON_RIGHT
                                                    },
                                                    14.0,
                                                    BLUE,
                                                )
                                                .into_element()
                                            })),
                                    ),
                            )
                            .child(
                                view().w_full().items_center().child(link(
                                    "chat-forget",
                                    || tr("Unpair desktop", "解除配对"),
                                    move || self.confirm_forget(),
                                )),
                            )
                    }))
                    .child(when(move || !idle() && !resuming(), move || {
                        view().gap(px(14.))
                            .child(
                                view()
                                    .w_full()
                                    .rounded(px(22.))
                                    .bg(PANEL)
                                    .border_1()
                                    .border_color(MUTED.opacity(0.14))
                                    .p(px(20.))
                                    .gap(px(16.))
                                    .child(
                                        text(move || match self.phase.get() {
                                            Phase::Verify(_) => tr("Compare this code with your desktop. Confirm on both devices only if they match.", "请与桌面核对验证码，仅在一致时于两端确认。"),
                                            Phase::Waiting => tr("Waiting for desktop confirmation…", "等待桌面端确认…"),
                                            _ => tr("Connecting…", "正在连接…"),
                                        })
                                        .text_size(px(15.))
                                        .line_height(px(22.))
                                        .text_color(MUTED),
                                    )
                                    .child(when(move || matches!(self.phase.get(), Phase::Verify(_)), move || {
                                        view().gap(px(4.))
                                            .child(
                                                view()
                                                    .w_full()
                                                    .rounded(px(16.))
                                                    .bg(PAPER)
                                                    .py(px(22.))
                                                    .items_center()
                                                    .justify_center()
                                                    .child(
                                                        text(move || match self.phase.get() {
                                                            Phase::Verify(code) => code,
                                                            _ => String::new(),
                                                        })
                                                        .test_id("chat-code")
                                                        .font_family("monospace")
                                                        .font_weight(FontWeight::BOLD)
                                                        .letter_spacing(px(2.))
                                                        .text_size(px(30.))
                                                        .text_color(INK),
                                                    ),
                                            )
                                            .child(
                                                view().pt(px(8.)).child(action(
                                                    "chat-confirm",
                                                    || tr("Codes match", "验证码一致，确认连接"),
                                                    move || {
                                                        if let Some(tx) = self.approval.replace(None) {
                                                            self.phase.set(Phase::Waiting);
                                                            let _ = tx.send(());
                                                        }
                                                    },
                                                )),
                                            )
                                    })),
                            )
                            .child(
                                view().w_full().items_center().child(link(
                                    "chat-cancel",
                                    || tr("Cancel", "取消"),
                                    move || self.disconnect(),
                                )),
                            )
                    }))
            )
    }
}
