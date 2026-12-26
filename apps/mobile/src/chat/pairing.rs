use super::*;
use crate::ui::{ICON_QR_CODE, paste_inline_button};

fn current_ticket(chat: &Chat, in_sheet: bool) -> String {
    if in_sheet {
        chat.add_invitation.get()
    } else {
        chat.invitation.get()
    }
}

/// Full-width primary Scan action (56 pt charcoal pill-card) above the paste form.
fn primary_scan_button(id: &'static str, press: impl Fn() + 'static) -> impl IntoElement {
    button()
        .test_id(id)
        .accessibility_label(tr("Scan QR code to connect", "扫码连接电脑"))
        .w_full()
        .h(px(56.))
        .rounded(px(16.))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(10.))
        .bg(BLUE_BUTTON)
        .transition_colors()
        .duration(120.)
        .ease_out()
        .active(|s| s.opacity(0.82))
        .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
        .on_press(press)
        .child(icon(ICON_QR_CODE, 22., BUTTON_TEXT))
        .child(
            text(i18n::pair_scan_primary_label)
                .text_size(px(17.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(BUTTON_TEXT),
        )
}

/// Full-width primary Connect button. Stays pressable when the invitation field
/// is empty so inline validation still fires, while softening visually.
fn primary_connect_button(
    id: &'static str,
    label: impl Fn() -> &'static str + 'static,
    ready: impl Fn() -> bool + 'static,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    let ready = std::rc::Rc::new(ready);
    let r1 = ready.clone();
    let r2 = ready;
    button()
        .test_id(id)
        .h(px(52.))
        .w_full()
        .rounded(px(16.))
        .flex_row()
        .items_center()
        .justify_center()
        .transition_colors()
        .duration(120.)
        .ease_out()
        .bg(move || {
            if r1() {
                BLUE_BUTTON
            } else {
                MUTED.opacity(0.10)
            }
        })
        .active(|s| s.opacity(0.82))
        .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
        .on_press(press)
        .child(
            text(label)
                .text_size(px(17.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || if r2() { BUTTON_TEXT } else { MUTED }),
        )
}

fn divider(label: &'static str) -> impl IntoElement {
    view()
        .w_full()
        .h(px(20.))
        .flex_row()
        .items_center()
        .gap(px(12.))
        .child(view().flex_1().h(px(0.5)).bg(MUTED.opacity(0.16)))
        .child(text(label).text_xs().text_color(MUTED))
        .child(view().flex_1().h(px(0.5)).bg(MUTED.opacity(0.16)))
}

/// Collapsed-by-default help disclosure for users who need step-by-step guidance.
fn pairing_guide_disclosure() -> impl IntoElement {
    let open = signal(false);
    let trigger = button()
        .test_id("chat-guide-toggle")
        .w_full()
        .min_h(px(44.))
        .rounded(px(12.))
        .px(px(4.))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .expanded(move || Some(open.get()))
        .active(|s| s.opacity(0.65))
        .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
        .on_press(move || open.update(|o| *o = !*o))
        .child(
            text(i18n::pair_guide_help)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(BLUE),
        )
        .child(dynamic(move || {
            icon(
                if open.get() {
                    ICON_CHEVRON_DOWN
                } else {
                    ICON_CHEVRON_RIGHT
                },
                12.0,
                BLUE,
            )
            .into_element()
        }));

    view().w_full().child(
        collapsible()
            .w_full()
            .open(open)
            .reveal(true)
            .child(trigger)
            .content(
                view()
                    .w_full()
                    .rounded(px(16.))
                    .bg(PANEL)
                    .border_1()
                    .border_color(MUTED.opacity(0.12))
                    .p(px(14.))
                    .gap(px(8.))
                    .child(
                        text(i18n::pair_guide_step_1())
                            .text_xs()
                            .line_height(px(18.))
                            .text_color(INK),
                    )
                    .child(
                        text(i18n::pair_guide_step_2())
                            .text_xs()
                            .line_height(px(18.))
                            .text_color(INK),
                    )
                    .child(
                        text(i18n::pair_guide_step_3())
                            .text_xs()
                            .line_height(px(18.))
                            .text_color(INK),
                    ),
            ),
    )
}

impl Chat {
    pub(super) fn pairing(self) -> impl IntoElement {
        self.pairing_form(false)
    }

    fn pairing_form(self, in_sheet: bool) -> impl IntoElement {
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
        let paste_handler = move || {
            let answer = clipboard_text();
            self.owner.run(|| {
                spawn(async move {
                    let pasted = answer.await;
                    if !idle() {
                        return;
                    }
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
                })
            });
        };
        let scan_press = move || {
            self.scan.launch(if in_sheet {
                crate::scan::ScanTarget::AddDesktop
            } else {
                crate::scan::ScanTarget::Main
            });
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
                    .pt(px(12.))
                    .pb_safe_area_plus(px(20.))
                    .gap(px(14.))
                    .child(when(move || idle() && !resuming(), move || {
                        let valid_ticket = move || {
                            let raw = current_ticket(&self, in_sheet);
                            !raw.trim().is_empty() && probe::Invite::parse(&raw).is_ok()
                        };
                        let connect_label = move || {
                            if valid_ticket() {
                                i18n::connect_desktop()
                            } else {
                                tr("Connect", "连接")
                            }
                        };

                        view()
                            .w_full()
                            .gap(px(12.))
                            .child(primary_scan_button(
                                if in_sheet { "add-scan-qr" } else { "chat-scan-qr" },
                                scan_press,
                            ))
                            .child(divider(i18n::pair_or_paste_divider()))
                            .child(
                                view()
                                    .w_full()
                                    .rounded(px(20.))
                                    .bg(PANEL)
                                    .border_1()
                                    .border_color(move || {
                                        if form_error().is_empty() {
                                            MUTED.opacity(0.13)
                                        } else {
                                            RED.opacity(0.55)
                                        }
                                    })
                                    .transition_colors()
                                    .duration(120.)
                                    .ease_out()
                                    .px(px(16.))
                                    .pt(px(6.))
                                    .pb(px(14.))
                                    .gap(px(10.))
                                    .child(
                                        view()
                                            .w_full()
                                            .h(px(44.))
                                            .flex_row()
                                            .items_center()
                                            .gap(px(6.))
                                            .child(
                                                text(|| tr("Pairing code", "配对码"))
                                                    .text_xs()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(MUTED)
                                                    .flex_none(),
                                            )
                                            .child(when(valid_ticket, move || {
                                                view()
                                                    .h(px(44.))
                                                    .flex_1()
                                                    .min_w_0()
                                                    .flex_row()
                                                    .items_center()
                                                    .justify_end()
                                                    .gap(px(4.))
                                                    .accessibility_live_region(|| nsh_core::LiveRegion::Polite)
                                                    .child(icon(crate::ui::ICON_CHECK, 13., GREEN))
                                                    .child(
                                                        text(i18n::invite_valid)
                                                            .test_id(if in_sheet {
                                                                "add-invite-valid"
                                                            } else {
                                                                "chat-invite-valid"
                                                            })
                                                            .text_xs()
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(GREEN),
                                                    )
                                            }))
                                            .child(
                                                view()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .items_end()
                                                    .child(paste_inline_button(
                                                        if in_sheet { "add-paste" } else { "chat-paste" },
                                                        i18n::pair_paste_short(),
                                                        paste_handler,
                                                    )),
                                            ),
                                    )
                                    .child(
                                        view()
                                            .w_full()
                                            .h(px(52.))
                                            .flex_row()
                                            .items_center()
                                            .pl(px(14.))
                                            .pr(px(4.))
                                            .rounded(px(14.))
                                            .bg(PAPER)
                                            .border_1()
                                            .border_color(move || {
                                                if form_error().is_empty() {
                                                    MUTED.opacity(0.18)
                                                } else {
                                                    RED.opacity(0.65)
                                                }
                                            })
                                            .transition_colors()
                                            .duration(120.)
                                            .ease_out()
                                            .focus_within(|s| s.border_color(BLUE).bg(PANEL))
                                            .child(
                                                input()
                                                    .test_id(if in_sheet { "add-invite" } else { "chat-invite" })
                                                    .label(|| tr("Pairing code", "配对码"))
                                                    .placeholder(i18n::pair_invite_placeholder())
                                                    .auto_fill(AutoFill::Off)
                                                    .auto_correct(false)
                                                    .auto_capitalize(AutoCapitalize::None)
                                                    // Invitations exceed 256 chars once direct LAN endpoints are included.
                                                    .max_length(2048)
                                                    .value(move || current_ticket(&self, in_sheet))
                                                    .on_change(move |s: &str| {
                                                        if in_sheet {
                                                            self.add_invitation.set(s.into());
                                                            self.add_error.set(String::new());
                                                        } else {
                                                            self.invitation.set(s.into());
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
                                                move || !current_ticket(&self, in_sheet).is_empty(),
                                                move || {
                                                    crate::ui::field_clear_button(
                                                        if in_sheet { "add-clear" } else { "chat-clear" },
                                                        tr("Clear pairing code", "清空配对码"),
                                                        move || {
                                                            if in_sheet {
                                                                self.add_invitation.set(String::new());
                                                                self.add_error.set(String::new());
                                                            } else {
                                                                self.invitation.set(String::new());
                                                                self.error.set(String::new());
                                                            }
                                                        },
                                                    )
                                                },
                                            )),
                                    )
                                    .child(
                                        dynamic(move || {
                                            if valid_ticket() {
                                                text(i18n::pair_valid_help())
                                                    .text_xs()
                                                    .line_height(px(18.))
                                                    .text_color(MUTED)
                                                    .into_element()
                                            } else {
                                                text(i18n::pair_desktop_hint())
                                                    .text_xs()
                                                    .line_height(px(18.))
                                                    .text_color(MUTED)
                                                    .into_element()
                                            }
                                        }),
                                    ),
                            )
                            .child(when(move || !form_error().is_empty(), move || {
                                text(form_error)
                                    .test_id(if in_sheet { "add-error" } else { "chat-error" })
                                    .text_size(px(14.))
                                    .line_height(px(20.))
                                    .text_color(RED)
                                    .accessibility_live_region(|| nsh_core::LiveRegion::Polite)
                            }))
                            .child(primary_connect_button(
                                if in_sheet { "add-connect" } else { "chat-connect" },
                                connect_label,
                                valid_ticket,
                                move || {
                                    if in_sheet {
                                        self.connect_add();
                                    } else {
                                        self.connect();
                                    }
                                },
                            ))
                            .child(when(move || !in_sheet && self.has_devices(), move || {
                                self.devices_button()
                            }))
                            .child(when(move || !in_sheet, pairing_guide_disclosure))
                            .child(crate::ui::trust_note(if in_sheet {
                                i18n::pair_trust_note()
                            } else {
                                i18n::pair_trust_first_note()
                            }))
                    }))
                    .child(when(move || !in_sheet && resuming() && self.has_devices(), move || {
                        self.devices_button()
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
                                button()
                                    .test_id("chat-retry-now")
                                    .w_full()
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
                        view()
                            .w_full()
                            .gap(px(14.))
                            .child(
                                view()
                                    .w_full()
                                    .rounded(px(20.))
                                    .bg(PANEL)
                                    .border_1()
                                    .border_color(MUTED.opacity(0.13))
                                    .p(px(20.))
                                    .gap(px(16.))
                                    .child(
                                        view()
                                            .w_full()
                                            .items_center()
                                            .gap(px(8.))
                                            .child(
                                                text(move || match current_phase() {
                                                    Phase::Verify(_) => i18n::pair_sas_title(),
                                                    Phase::Waiting => tr("Waiting for desktop confirmation", "等待桌面端确认"),
                                                    _ => tr("Connecting", "正在连接"),
                                                })
                                                .text_size(px(20.))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(INK)
                                                .text_center(),
                                            )
                                            .child(
                                                text(move || match current_phase() {
                                                    Phase::Verify(_) => i18n::pair_sas_compare(),
                                                    Phase::Waiting => tr("Confirm the matching code on your computer.", "请在电脑端确认一致的验证码。"),
                                                    _ => tr("Establishing an encrypted link…", "正在建立加密连接…"),
                                                })
                                                .text_size(px(14.))
                                                .line_height(px(20.))
                                                .text_center()
                                                .text_color(MUTED),
                                            ),
                                    )
                                    .child(when(move || matches!(current_phase(), Phase::Verify(_)), move || {
                                        view()
                                            .w_full()
                                            .rounded(px(16.))
                                            .bg(PAPER)
                                            .border_1()
                                            .border_color(MUTED.opacity(0.12))
                                            .py(px(22.))
                                            .px(px(12.))
                                            .items_center()
                                            .justify_center()
                                            .gap(px(10.))
                                            .child(
                                                text(move || match current_phase() {
                                                    Phase::Verify(code) => code,
                                                    _ => String::new(),
                                                })
                                                .test_id(if in_sheet { "add-chat-code" } else { "chat-code" })
                                                .font_family("monospace")
                                                .font_weight(FontWeight::BOLD)
                                                .letter_spacing(px(3.))
                                                .text_size(px(32.))
                                                .text_color(INK)
                                                .text_center(),
                                            )
                                            .child(
                                                text(i18n::pair_sas_only_if_match())
                                                    .text_xs()
                                                    .text_center()
                                                    .text_color(MUTED),
                                            )
                                    }))
                                    .child(when(move || matches!(current_phase(), Phase::Verify(_)), move || {
                                        button()
                                            .test_id(if in_sheet { "add-chat-confirm" } else { "chat-confirm" })
                                            .accessibility_label(tr("Codes match, confirm connection", "验证码一致，确认连接"))
                                            .w_full()
                                            .h(px(52.))
                                            .rounded(px(16.))
                                            .flex_row()
                                            .items_center()
                                            .justify_center()
                                            .gap(px(8.))
                                            .bg(BLUE_BUTTON)
                                            .transition_colors()
                                            .duration(120.)
                                            .ease_out()
                                            .active(|s| s.opacity(0.82))
                                            .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
                                            .on_press(move || {
                                                let approval = if in_sheet { self.add_approval.replace(None) } else { self.approval.replace(None) };
                                                if let Some(tx) = approval {
                                                    if in_sheet { self.add_phase.set(Phase::Waiting); } else { self.phase.set(Phase::Waiting); }
                                                    let _ = tx.send(());
                                                }
                                            })
                                            .child(icon(crate::ui::ICON_CHECK, 18., BUTTON_TEXT))
                                            .child(
                                                text(i18n::pair_sas_confirm)
                                                    .text_size(px(16.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(BUTTON_TEXT),
                                            )
                                    }))
                            )
                            .child(
                                view().w_full().items_center().child(link(
                                    if in_sheet { "add-chat-cancel" } else { "chat-cancel" },
                                    move || match current_phase() {
                                        Phase::Verify(_) => i18n::pair_sas_mismatch(),
                                        _ => tr("Cancel", "取消"),
                                    },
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
        self.add_open.set(true);
    }

    pub(crate) fn close_add(self) {
        if !self.add_open.get_untracked() {
            return;
        }
        self.stop_add_attempt();
        self.add_open.set(false);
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
                    .child(nav_stack().flex_1().w_full().child(self.add_desktop_page()))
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
                        .child(self.pairing_form(true)),
                ),
        )
    }
}
