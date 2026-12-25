use super::*;

impl Chat {
    pub(super) fn pairing(self, routes: Signal<Vec<Route>>) -> impl IntoElement {
        self.pairing_form(false, routes)
    }

    fn pairing_form(self, in_sheet: bool, routes: Signal<Vec<Route>>) -> impl IntoElement {
        let idle = move || {
            if in_sheet {
                self.add_phase.get() == Phase::Offline
            } else {
                self.phase.get() == Phase::Offline
            }
        };
        let resuming = move || !in_sheet && self.phase.get() == Phase::Reconnecting;
        let current_phase = move || {
            if in_sheet {
                self.add_phase.get()
            } else {
                self.phase.get()
            }
        };
        let form_error = move || {
            if in_sheet {
                self.add_error.get()
            } else {
                self.error.get()
            }
        };
        scroll()
            .test_id(if in_sheet { "add-pairing-scroll" } else { "chat-pairing-scroll" })
            .flex_1()
            .w_full()
            .keyboard_taps(KeyboardTaps::Handled)
            .keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
            .child(
                view()
                    .w_full()
                    .px(px(20.))
                    .pt(px(14.))
                    .pb_safe_area_plus(px(20.))
                    .gap(px(16.))
                    .child(when(
                        move || !in_sheet && self.has_devices() && (idle() || resuming()),
                        move || self.devices_button(),
                    ))
                    .child(when(move || idle() && !resuming(), move || {
                        view().gap(px(14.))
                            .child(
                                text(|| tr(
                                    "Open a project on your computer. In Settings → Mobile test, create an invitation, then paste its link here.",
                                    "在电脑上打开项目，前往「设置 → 手机联测」，生成邀请并复制邀请链接后粘贴到下方。",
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
                                                    .test_id(if in_sheet { "add-relay" } else { "chat-relay" })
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
                                                    .gap(px(8.))
                                                    .child(
                                                        view()
                                                            .w_full()
                                                            .h(px(52.))
                                                            .flex_row()
                                                            .items_center()
                                                            .pl(px(14.))
                                                            .pr(px(4.))
                                                            .rounded_2xl()
                                                            .bg(PAPER)
                                                            .border_1()
                                                            .border_color(MUTED.opacity(0.18))
                                                            .focus_within(|s| s.border_color(BLUE))
                                                            .child(
                                                                input()
                                                                    .test_id(if in_sheet { "add-invite" } else { "chat-invite" })
                                                                    .label(move || tr("Session invitation", "会话邀请"))
                                                                    .placeholder(move || tr("Paste peno://pair?… from your desktop", "粘贴以 peno://pair? 开头的邀请"))
                                                                    .auto_fill(AutoFill::Off)
                                                                    .auto_correct(false)
                                                                    .auto_capitalize(AutoCapitalize::None)
                                                                    // Invitations exceed 256 chars once direct LAN endpoints are included.
                                                                    .max_length(2048)
                                                                    .value(move || {
                                                                        if in_sheet {
                                                                            self.add_invitation.get()
                                                                        } else {
                                                                            self.invitation.get()
                                                                        }
                                                                    })
                                                                    .on_change(move |s: &str| {
                                                                        if in_sheet {
                                                                            self.add_invitation.set(s.into());
                                                                        } else {
                                                                            self.invitation.set(s.into());
                                                                        }
                                                                        self.add_error.set(String::new());
                                                                        if !in_sheet {
                                                                            self.error.set(String::new());
                                                                        }
                                                                    })
                                                                    .on_submit(move |_: &str| {
                                                                        if in_sheet {
                                                                            self.connect_add();
                                                                        } else {
                                                                            self.connect();
                                                                        }
                                                                    })
                                                                    .flex_1()
                                                                    .min_w(px(0.))
                                                                    .h(px(44.))
                                                                    .text_color(INK)
                                                                    .text_size(px(15.)),
                                                            )
                                                            .child(when(
                                                                move || {
                                                                    if in_sheet {
                                                                        !self.add_invitation.get().is_empty()
                                                                    } else {
                                                                        !self.invitation.get().is_empty()
                                                                    }
                                                                },
                                                                move || {
                                                                    crate::ui::field_clear_button(
                                                                        if in_sheet { "add-clear" } else { "chat-clear" },
                                                                        tr("Clear invitation", "清空会话邀请"),
                                                                        move || {
                                                                            if in_sheet {
                                                                                self.add_invitation.set(String::new());
                                                                            } else {
                                                                                self.invitation.set(String::new());
                                                                            }
                                                                            self.add_error.set(String::new());
                                                                            if !in_sheet {
                                                                                self.error.set(String::new());
                                                                            }
                                                                        },
                                                                    )
                                                                },
                                                            )),
                                                    )
                                                    .child(
                                                        view()
                                                            .w_full()
                                                            .flex_row()
                                                            .gap(px(8.))
                                                            .child(crate::ui::field_action_button(
                                                                crate::ui::FieldAction::Paste,
                                                                if in_sheet { "add-paste" } else { "chat-paste" },
                                                                tr("Paste invitation", "粘贴邀请"),
                                                                move || {
                                                                    let answer = clipboard_text();
                                                                    self.owner.run(|| { spawn(async move {
                                                                        let pasted = answer.await;
                                                                        if !idle() { return; }
                                                                        let trimmed = pasted.trim().to_owned();
                                                                        if in_sheet {
                                                                            self.add_invitation.set(trimmed);
                                                                        } else {
                                                                            self.invitation.set(trimmed);
                                                                        }
                                                                        if probe::Invite::parse(&pasted).is_ok() {
                                                                            self.add_error.set(String::new());
                                                                            if !in_sheet {
                                                                                self.error.set(String::new());
                                                                            }
                                                                        } else {
                                                                            let message = crate::i18n::invitation_error(&pasted);
                                                                            if !in_sheet {
                                                                                self.error.set(message.into());
                                                                            }
                                                                            self.add_error.set(message.into());
                                                                        }
                                                                    }); });
                                                                },
                                                            ))
                                                            .child(crate::ui::field_action_button(
                                                                crate::ui::FieldAction::Scan,
                                                                if in_sheet { "add-scan-qr" } else { "chat-scan-qr" },
                                                                tr("Scan QR code", "扫码"),
                                                                move || {
                                                                    self.scan.launch(if in_sheet {
                                                                        crate::scan::ScanTarget::AddDesktop
                                                                    } else {
                                                                        crate::scan::ScanTarget::Main
                                                                    });
                                                                },
                                                            )),
                                                    ),
                                            ),
                                    ),
                            )
                            .child(action(
                                if in_sheet { "add-connect" } else { "chat-connect" },
                                || tr("Connect", "连接"),
                                move || {
                                    if in_sheet {
                                        self.connect_add();
                                    } else {
                                        self.connect();
                                    }
                                },
                            ))
                            .child(when(move || !form_error().is_empty(), move || {
                                text(form_error)
                                    .test_id(if in_sheet { "add-error" } else { "chat-error" })
                                    .text_size(px(14.))
                                    .line_height(px(20.))
                                    .text_color(RED)
                                    .py(px(8.))
                            }))
                            .child(
                                view().w_full().items_center().child(link(
                                    if in_sheet { "add-test-connection" } else { "show-diagnostics" },
                                    || tr("Test connection only", "仅测试连接"),
                                    move || {
                                        self.invitation.set(String::new());
                                        if in_sheet {
                                            let model = self.diag_model.with(|m| *m);
                                            model.address.set(self.address.get_untracked());
                                            model.report.set(Report::default());
                                            self.add_diag_open.set(true);
                                        } else {
                                            open_diagnostics(routes);
                                        }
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
                                        text(move || match current_phase() {
                                            Phase::Verify(_) => tr("Compare this code with your desktop. Confirm on both devices only if they match.", "请与桌面核对验证码，仅在一致时于两端确认。"),
                                            Phase::Waiting => tr("Waiting for desktop confirmation…", "等待桌面端确认…"),
                                            _ => tr("Connecting…", "正在连接…"),
                                        })
                                        .text_size(px(15.))
                                        .line_height(px(22.))
                                        .text_color(MUTED),
                                    )
                                    .child(when(move || matches!(current_phase(), Phase::Verify(_)), move || {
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
                                                        text(move || match current_phase() {
                                                            Phase::Verify(code) => code,
                                                            _ => String::new(),
                                                        })
                                                        .test_id(if in_sheet { "add-chat-code" } else { "chat-code" })
                                                        .font_family("monospace")
                                                        .font_weight(FontWeight::BOLD)
                                                        .letter_spacing(px(2.))
                                                        .text_size(px(30.))
                                                        .text_color(INK),
                                                    ),
                                            )
                                            .child(
                                                view().pt(px(8.)).child(action(
                                                    if in_sheet { "add-chat-confirm" } else { "chat-confirm" },
                                                    || tr("Codes match", "验证码一致，确认连接"),
                                                    move || {
                                                        let approval = if in_sheet { self.add_approval.replace(None) } else { self.approval.replace(None) };
                                                        if let Some(tx) = approval {
                                                            if in_sheet { self.add_phase.set(Phase::Waiting); } else { self.phase.set(Phase::Waiting); }
                                                            let _ = tx.send(());
                                                        }
                                                    },
                                                )),
                                            )
                                    })),
                            )
                            .child(
                                view().w_full().items_center().child(link(
                                    if in_sheet { "add-chat-cancel" } else { "chat-cancel" },
                                    || tr("Cancel", "取消"),
                                    move || {
                                        if in_sheet { self.stop_add_attempt(); } else { self.disconnect(); }
                                    },
                                )),
                            )
                    }))
            )
    }

    pub(super) fn open_add(self) {
        dismiss_keyboard();
        self.add_invitation.set(String::new());
        self.add_error.set(String::new());
        self.add_phase.set(Phase::Offline);
        self.add_diag_open.set(false);
        // Link v2 invitations carry their own relay/direct endpoints; keep the field
        // editable for diagnostics and display the default relay as a hint.
        self.address.set(probe::default_relay_url());
        self.add_open.set(true);
    }

    pub(crate) fn close_add(self) {
        if !self.add_open.get_untracked() {
            return;
        }
        if self.add_diag_open.get_untracked() {
            let model = self.diag_model.with(|m| *m);
            if let Some(cancel) = model.cancel.replace(None) {
                let _ = cancel.send(());
            }
        }
        self.stop_add_attempt();
        self.add_open.set(false);
        self.add_diag_open.set(false);
        self.add_error.set(String::new());
        self.add_invitation.set(String::new());
        self.add_phase.set(Phase::Offline);
    }

    fn stop_add_attempt(self) {
        if let Some(tx) = self.add_cancel.replace(None) {
            let _ = tx.send(());
        }
        self.add_approval.replace(None);
        self.add_phase.set(Phase::Offline);
    }

    pub(super) fn connect_add(self) {
        if self.devices.with_untracked(|d| d.locked) {
            self.add_error.set(crate::i18n::pairings_locked().into());
            return;
        }
        if self.add_phase.get_untracked() != Phase::Offline {
            return;
        }
        dismiss_keyboard();
        let ticket = self.add_invitation.get_untracked();
        let invite = match probe::Invite::parse(&ticket) {
            Ok(invite) => invite,
            Err(_) => {
                self.add_error
                    .set(crate::i18n::invitation_error(&ticket).into());
                return;
            }
        };
        let relay = invite.relay.clone().unwrap_or_default();
        let direct_only = invite.relay.is_none();
        let Some(identity) = self.devices.with_untracked(|d| d.phone_identity()) else {
            self.add_error.set(crate::i18n::pairings_locked().into());
            return;
        };
        let token = self.devices.with_untracked(|d| d.relay_token(&relay));
        self.add_invitation.set(String::new());
        self.add_error.set(String::new());
        self.add_phase.set(Phase::Connecting);
        let (cancel, mut stop) = oneshot::channel();
        self.add_cancel.replace(Some(cancel));
        self.owner.run(|| {
            spawn(async move {
                let paired = tokio::select! {
                    biased;
                    _ = &mut stop => None,
                    result = probe::phone_pair(&ticket, &identity, token.as_deref(), |code, tx| {
                        self.add_approval.replace(Some(tx));
                        self.add_phase.set(Phase::Verify(code));
                    }) => Some(result),
                };
                let Some(result) = paired else {
                    // Cancelled Add pairing: leave the current desktop connection alone.
                    self.add_cancel.replace(None);
                    self.add_approval.replace(None);
                    self.add_phase.set(Phase::Offline);
                    return;
                };
                match result {
                    Ok((new_link, credentials)) => {
                        self.add_cancel.replace(None);
                        self.add_approval.replace(None);
                        self.add_open.set(false);
                        self.add_diag_open.set(false);
                        self.add_phase.set(Phase::Offline);

                        self.begin_fresh_switch(credentials.clone());
                        self.run_fresh_link(new_link, credentials).await;
                    }
                    Err(err) => {
                        self.add_cancel.replace(None);
                        self.add_approval.replace(None);
                        self.add_phase.set(Phase::Offline);
                        let message = if direct_only {
                            crate::i18n::direct_link_error(err)
                        } else {
                            link_error(err)
                        };
                        self.add_error.set(message.to_owned());
                    }
                }
            });
        });
    }

    async fn run_fresh_link(self, link: probe::Phone, credentials: Credentials) {
        self.restore_drafts_only();
        self.address.set(endpoint_display(&credentials));
        self.error.set(String::new());
        self.reconnect.set(None);
        self.clear_diag();
        self.phase.set(Phase::Online);
        self.check_permission(false);
        let (cancel, mut stop) = oneshot::channel();
        self.cancel.replace(Some(cancel));
        self.drive(Some(link), credentials, &mut stop).await;
    }

    pub(super) fn restore_drafts_only(self) {
        if let Some(key) = self.devices.with_untracked(Devices::draft_key) {
            self.previews.restore(Some(key.clone()));
            self.drafts.replace(load_drafts(&key));
            self.file_drafts.replace(
                self.parked_files
                    .with(|all| all.remove(&key).unwrap_or_default()),
            );
        }
    }

    pub(super) fn add_desktop_sheet(self) -> impl IntoElement {
        let model = self.diag_model.with(|m| *m);
        let presentation = if nsh_core::element::os() == Os::Ios {
            ModalPresentation::PageSheet
        } else {
            ModalPresentation::FullScreen
        };
        when(
            move || self.add_open.get(),
            move || {
                dialog()
                    .test_id("add-desktop-sheet")
                    .presentation(presentation)
                    .close_on_swipe(true)
                    .on_cancel(move || self.close_add())
                    .flex_1()
                    .w_full()
                    .bg(PAPER)
                    .child(nav_stack().flex_1().w_full().child(each(
                        move || {
                            if self.add_diag_open.get() {
                                vec![0_u8, 1_u8]
                            } else {
                                vec![0_u8]
                            }
                        },
                        |step: &u8| *step,
                        move |step, _| match step.get_untracked() {
                            0 => self.add_desktop_page(),
                            _ => diagnostics::diagnostic_page(
                                model,
                                self.routes,
                                Some(self.add_diag_open),
                            ),
                        },
                    )))
            },
        )
    }

    fn add_desktop_page(self) -> NavPage {
        header_style(
            nav_page()
                .title(tr("Add desktop", "添加电脑"))
                .header_back_title(tr("Add desktop", "添加电脑"))
                .header_back_visible(false)
                .header_left_system_item(HeaderSystemItem::Cancel)
                .header_left(
                    button()
                        .test_id("add-desktop-cancel")
                        .accessibility_label(tr("Cancel", "取消"))
                        .min_w(px(44.))
                        .h(px(44.))
                        .px_2()
                        .rounded_xl()
                        .items_center()
                        .justify_center()
                        .active(|s| s.bg(BLUE.opacity(0.1)))
                        .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
                        .on_press(move || self.close_add())
                        .child(text(|| tr("Cancel", "取消")).text_base().text_color(BLUE)),
                )
                .child(
                    view()
                        .flex_1()
                        .w_full()
                        .bg(PAPER)
                        .pb_keyboard()
                        .child(self.pairing_form(true, self.routes)),
                ),
        )
    }
}
