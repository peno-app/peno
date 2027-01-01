use super::*;
use crate::ui::{self, ActionStyle, action_button, icon_control, row_control};
use nsh_core::LiveRegion;

/// The laptop and phone share a 256 × 144 coordinate system with the V2 art.
/// Keep the actual app mark as a separate asset: the native SVG renderer draws paths,
/// not embedded raster images. Both layers scale with the same containing view.
fn pairing_art(compact: impl Fn() -> bool + 'static) -> impl IntoElement {
    let drawing = || {
        use std::fmt::Write;
        let mut dots = String::new();
        for i in -6..=6 {
            for j in -3..=3 {
                if i * i + 3 * j * j < 42 {
                    let _ = write!(
                        dots,
                        r#"<circle cx="{}" cy="{}" r="1.15"/>"#,
                        20 * i,
                        20 * j
                    );
                }
            }
        }
        let art = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-128 -72 256 144">
            <g fill="{outline}">{dots}</g>
            <path d="M-66 38C-113 32-101-30-38-45S79-45 84-16" fill="none" stroke="{muted}" stroke-opacity="0.6" stroke-width="1.4" stroke-dasharray="3 5" stroke-linecap="round"/>
            <circle cx="-85" cy="-22" r="5" fill="{orange}" stroke="{paper}" stroke-width="1.5"/>
            <rect x="-68" y="-32" width="111" height="73" rx="10" fill="{coal}" stroke="{rail}" stroke-width="1.5"/>
            <rect x="-62" y="-26" width="99" height="61" rx="6" fill="{ivory}"/>
            <rect x="-85" y="43" width="145" height="7" rx="3" fill="{coal}"/>
            <g transform="translate(55 10) rotate(9)">
                <rect x="-24" y="-40" width="48" height="84" rx="11" fill="{coal}" stroke="{paper}" stroke-width="3"/>
                <rect x="-19" y="-35" width="38" height="74" rx="7" fill="{ivory}"/>
                <rect x="-7" y="-32" width="14" height="4" rx="2" fill="{coal}"/>
                <path d="M-8 2l5 5L8-4" fill="none" stroke="{coal}" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/>
            </g>
            <circle cx="77" cy="-37" r="9" fill="{orange}" stroke="{paper}" stroke-width="3"/>
        </svg>"#,
            outline = color(OUTLINE).to_hex(),
            muted = color(MUTED).to_hex(),
            orange = color(BRAND_ORANGE).to_hex(),
            paper = color(PAPER).to_hex(),
            ivory = color(IVORY).to_hex(),
            coal = color(HERO_DARK).to_hex(),
            rail = color(VIEWER).to_hex(),
        );
        ImageSrc::svg_markup(&art)
    };
    view()
        .test_id("pairing-art")
        .self_center()
        .accessibility_elements_hidden(true)
        .pointer_events(PointerEvents::None)
        .w_full()
        .max_w(move || {
            px(if window().height < px(700.) || font_scale() > 1.3 {
                160.
            } else if compact() {
                224.
            } else {
                256.
            })
        })
        .aspect_ratio(256. / 144.)
        .child(svg(drawing).absolute().inset_0().w_full().h_full())
        .child(
            image(asset!("logo.png"))
                .absolute()
                .left(relative(95.5 / 256.))
                .top(relative(56.5 / 144.))
                .w(relative(39. / 256.))
                .h(relative(39. / 144.)),
        )
}

fn compact_layout() -> bool {
    window().height < px(740.) || font_scale() > 1.3 || keyboard_height() > px(0.)
}

fn title(label: impl Fn() -> &'static str + 'static) -> impl IntoElement {
    text(label)
        .role(AccessibilityRole::Header)
        .text_center()
        .text_size(px(27.))
        .max_font_size_multiplier(1.35)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(INK)
}

fn guide(open: Signal<bool>) -> impl IntoElement {
    let steps = [
        i18n::pair_guide_step_1(),
        i18n::pair_guide_step_2(),
        i18n::pair_guide_step_3(),
    ];
    collapsible()
        .w_full()
        .open(open)
        .reveal(!reduce_motion())
        .child(
            row_control("chat-guide-toggle")
                .w_full()
                .rounded_xl()
                .px_2()
                .gap_3()
                .expanded(move || Some(open.get()))
                .on_press(move || open.update(|o| *o = !*o))
                .child(icon(ui::ICON_BOOK, 20., MUTED))
                .child(
                    text(i18n::pair_guide_help)
                        .min_w_0()
                        .flex_1()
                        .text_base()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(INK),
                )
                .child(ui::disclosure_chevron(open)),
        )
        .content(
            view()
                .gap_4()
                .p_2()
                .children(steps.into_iter().enumerate().map(|(i, step)| {
                    view()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .child(
                            view()
                                .flex_none()
                                .rounded_full()
                                .size(|| px(28. * font_scale().max(1.)))
                                .bg(ACCENT_TINT)
                                .items_center()
                                .justify_center()
                                .child(
                                    text((i + 1).to_string())
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(BLUE),
                                ),
                        )
                        .child(text(step).flex_1().min_w_0().text_base().text_color(INK))
                })),
        )
}

impl Chat {
    pub(super) fn pairing(self) -> impl IntoElement {
        view()
            .w_full()
            .flex_1()
            .child(
                view()
                    .w_full()
                    .px_5()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(
                        when(
                            move || self.phase.get() == Phase::Reconnecting,
                            move || {
                                view()
                                    .w_full()
                                    .flex_row()
                                    .items_center()
                                    .child(self.devices_button())
                                    .child(
                                        text(move || self.active_desktop_label())
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_center()
                                            .text_lg()
                                            .text_color(INK)
                                            .font_weight(FontWeight::SEMIBOLD),
                                    )
                                    .child(view().w_12())
                            },
                        )
                        .otherwise(move || {
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap_3()
                                .child(
                                    view()
                                        .size(px(38.))
                                        .rounded_lg()
                                        .overflow_hidden()
                                        .accessibility_elements_hidden(true)
                                        .child(image(asset!("logo.png")).w_full().h_full()),
                                )
                                .child(
                                    text("Peno")
                                        .flex_1()
                                        .text_2xl()
                                        .max_font_size_multiplier(1.3)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(INK),
                                )
                                .child(self.devices_button())
                        }),
                    ),
            )
            .child(self.pairing_form(false))
    }

    fn pairing_form(self, in_sheet: bool) -> impl IntoElement {
        let phase = if in_sheet { self.add_phase } else { self.phase };
        scroll()
            .test_id(if in_sheet {
                "add-pairing-scroll"
            } else {
                "chat-pairing-scroll"
            })
            .flex_1()
            .w_full()
            .keyboard_taps(KeyboardTaps::Handled)
            .keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
            .child(
                view()
                    .w_full()
                    .max_w(px(520.))
                    .self_center()
                    .px(move || {
                        px(if phase.get() == Phase::Offline {
                            22.
                        } else {
                            24.
                        })
                    })
                    .style_when(compact_layout, |s| s.px_4())
                    .pb(|| {
                        if keyboard_height() > px(0.) {
                            px(16.)
                        } else {
                            safe_area().bottom + px(8.)
                        }
                    })
                    .child(
                        when(
                            move || phase.get() == Phase::Offline,
                            move || self.invitation_form(in_sheet),
                        )
                        .otherwise(move || {
                            when(
                                move || phase.get() == Phase::Reconnecting,
                                move || self.reconnect_view(),
                            )
                            .otherwise(move || self.pairing_progress(in_sheet, phase))
                        }),
                    ),
            )
    }

    fn invitation_form(self, in_sheet: bool) -> impl IntoElement {
        let ticket = if in_sheet {
            self.add_invitation
        } else {
            self.invitation
        };
        let error = if in_sheet { self.add_error } else { self.error };
        let guide_open = signal(false);
        let valid =
            computed(move || ticket.with(|s| !s.is_empty() && probe::Invite::parse(s).is_ok()));
        let failed = move || error.with(|message| !message.is_empty());
        let submit = move || {
            if in_sheet {
                self.connect_add()
            } else {
                self.connect()
            }
        };
        let paste = move || {
            let previous = ticket.get_untracked();
            let answer = clipboard_text();
            // The form owns this task: closing Add or starting a connection cancels it.
            spawn(async move {
                let pasted = answer.await.trim().to_owned();
                if ticket.get_untracked() != previous {
                    return;
                }
                let message = if probe::Invite::parse(&pasted).is_ok() {
                    ""
                } else {
                    i18n::invitation_error(&pasted)
                };
                batch(|| {
                    ticket.set(pasted);
                    error.set(message.to_owned());
                });
            });
        };
        let target = if in_sheet {
            crate::scan::ScanTarget::AddDesktop
        } else {
            crate::scan::ScanTarget::Main
        };
        // Keep the scan action aligned across translations. The guidance slot
        // reserves two lines at normal type, but can grow for larger text.
        let compact = move || compact_layout() || (in_sheet && window().height < px(760.));
        view()
            .w_full()
            .pt(move || px(if in_sheet { 16. } else { 20. }))
            .gap_6()
            .style_when(compact, |s| s.pt_2().gap_3())
            .child(when(
                move || !guide_open.get() && keyboard_height() == px(0.),
                move || pairing_art(move || in_sheet),
            ))
            .child(
                view()
                    .gap_4()
                    .pt_3()
                    .style_when(compact, |s| s.pt_0().gap_2())
                    .when(!in_sheet, |s| s.child(title(i18n::connect_desktop)))
                    .child(
                        text(move || {
                            if in_sheet {
                                i18n::pair_add_hint()
                            } else {
                                i18n::pair_desktop_hint()
                            }
                        })
                        .self_center()
                        .max_w(px(330.))
                        .text_base()
                        .line_height(px(23.))
                        .min_h(move || px(if compact() { 0. } else { 46. }))
                        .text_center()
                        .text_color(MUTED),
                    ),
            )
            .child(
                action_button(
                    if in_sheet {
                        "add-scan-qr"
                    } else {
                        "chat-scan-qr"
                    },
                    i18n::pair_scan_primary_label,
                    Some(ui::ICON_QR_CODE),
                    move || {
                        if valid.get() {
                            ActionStyle::Outline
                        } else {
                            ActionStyle::Primary
                        }
                    },
                )
                .min_h(px(54.))
                .accessibility_label(tr("Scan QR code to connect", "扫码连接电脑"))
                .on_press(move || self.scan.launch(target)),
            )
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_6()
                    .px(px(2.))
                    .min_h(px(26.))
                    .child(view().flex_1().h(px(1.)).bg(BORDER))
                    .child(
                        text(i18n::pair_or_paste_divider)
                            .text_sm()
                            .text_center()
                            .text_color(MUTED)
                            .min_w_0()
                            .flex_shrink(1.),
                    )
                    .child(view().flex_1().h(px(1.)).bg(BORDER)),
            )
            .child(
                view()
                    .gap_4()
                    .child(
                        view()
                            .gap_2()
                            .child(
                                view()
                                    .test_id(if in_sheet {
                                        "add-invite-field"
                                    } else {
                                        "chat-invite-field"
                                    })
                                    .w_full()
                                    .min_h(px(56.))
                                    .flex_row()
                                    .items_center()
                                    .pl_4()
                                    .pr_1()
                                    .gap_2()
                                    .rounded(px(15.))
                                    .bg(PANEL)
                                    .border(move || {
                                        px(if failed() || valid.get() { 1.5 } else { 1. })
                                    })
                                    .border_color(move || {
                                        if failed() {
                                            RED
                                        } else if valid.get() {
                                            FOCUS
                                        } else {
                                            OUTLINE
                                        }
                                    })
                                    .transition_colors()
                                    .duration(ui::feedback_ms)
                                    .ease_out()
                                    .focus_within(move |s| {
                                        s.border_color(move || if failed() { RED } else { FOCUS })
                                    })
                                    .child(icon(ui::ICON_LINK, 20., MUTED))
                                    .child(
                                        input()
                                            .test_id(if in_sheet {
                                                "add-invite"
                                            } else {
                                                "chat-invite"
                                            })
                                            .label(|| tr("Pairing code", "配对码"))
                                            .placeholder(i18n::pair_invite_placeholder)
                                            .placeholder_color(|| color(MUTED))
                                            .caret_color(|| color(FOCUS))
                                            .auto_fill(AutoFill::Off)
                                            .auto_correct(false)
                                            .auto_capitalize(AutoCapitalize::None)
                                            .keyboard_type(KeyboardType::Url)
                                            .return_key_type(ReturnKeyType::Go)
                                            // Invitations with LAN endpoints can be much longer than 256 characters.
                                            .max_length(2048)
                                            .value(ticket)
                                            .on_change(move |s: &str| {
                                                ticket.set(s.into());
                                                error.set(String::new());
                                            })
                                            .on_submit(move |_: &str| submit())
                                            .flex_1()
                                            .min_w_0()
                                            .h(|| px((32. * font_scale()).max(48.)))
                                            .text_base()
                                            .text_color(INK),
                                    )
                                    .child(
                                        when(
                                            move || ticket.with(|s| !s.is_empty()),
                                            move || {
                                                ui::field_clear_button(
                                                    if in_sheet {
                                                        "add-clear"
                                                    } else {
                                                        "chat-clear"
                                                    },
                                                    tr("Clear pairing code", "清空配对码"),
                                                    move || {
                                                        ticket.set(String::new());
                                                        error.set(String::new());
                                                    },
                                                )
                                            },
                                        )
                                        .otherwise(
                                            move || {
                                                ui::paste_inline_button(
                                                    if in_sheet {
                                                        "add-paste"
                                                    } else {
                                                        "chat-paste"
                                                    },
                                                    i18n::pair_paste_short(),
                                                    paste,
                                                )
                                            },
                                        ),
                                    ),
                            )
                            .child(when(
                                move || failed() || valid.get(),
                                move || {
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap_2()
                                        .accessibility_live_region(|| LiveRegion::Polite)
                                        .child(
                                            when(failed, || icon(ui::ICON_WARNING, 18., RED))
                                                .otherwise(|| icon(ui::ICON_CHECK, 18., GREEN)),
                                        )
                                        .child(
                                            when(failed, move || {
                                                text(move || error.get())
                                                    .test_id(if in_sheet {
                                                        "add-error"
                                                    } else {
                                                        "chat-error"
                                                    })
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_sm()
                                                    .text_color(RED)
                                            })
                                            .otherwise(move || {
                                                text(i18n::invite_valid)
                                                    .test_id(if in_sheet {
                                                        "add-invite-valid"
                                                    } else {
                                                        "chat-invite-valid"
                                                    })
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_sm()
                                                    .text_color(GREEN)
                                            }),
                                        )
                                },
                            )),
                    )
                    // Keep the quiet action reachable: submitting an empty field explains how to fix it.
                    .child(
                        action_button(
                            if in_sheet {
                                "add-connect"
                            } else {
                                "chat-connect"
                            },
                            || tr("Connect", "连接"),
                            None,
                            move || {
                                if valid.get() {
                                    ActionStyle::Primary
                                } else {
                                    ActionStyle::Quiet
                                }
                            },
                        )
                        .accessibility_hint(i18n::pair_valid_help())
                        .on_press(submit),
                    )
                    .when(!in_sheet, |s| s.child(guide(guide_open))),
            )
            .child(ui::trust_note(if in_sheet {
                i18n::pair_trust_note()
            } else {
                i18n::pair_trust_first_note()
            }))
    }

    fn pairing_progress(self, in_sheet: bool, phase: Signal<Phase>) -> impl IntoElement {
        let approval = if in_sheet {
            self.add_approval
        } else {
            self.approval
        };
        let verifying = move || phase.with(|p| matches!(p, Phase::Verify(_)));
        let waiting = move || phase.get() == Phase::Waiting;
        // Waiting carries no payload. Retain the exact SAS only for this attempt, not across retries.
        let confirmed_code = signal(String::new());
        let code = move || match phase.get() {
            Phase::Verify(value) => value,
            Phase::Waiting => confirmed_code.get(),
            _ => String::new(),
        };
        view()
            .w_full()
            .pt_12()
            .gap_8()
            .style_when(compact_layout, |s| s.pt_4().gap_4())
            .child(pairing_art(|| false))
            .child(
                view()
                    .gap_3()
                    .accessibility_live_region(|| LiveRegion::Polite)
                    .child(title(move || match phase.get() {
                        Phase::Verify(_) => i18n::pair_sas_title(),
                        Phase::Waiting => tr("Confirm on your computer", "请在电脑上确认"),
                        _ => tr("Connecting…", "正在连接…"),
                    }))
                    .child(
                        text(move || match phase.get() {
                            Phase::Verify(_) => i18n::pair_sas_compare(),
                            Phase::Waiting => i18n::pair_waiting_hint(),
                            _ => i18n::pair_connecting_hint(),
                        })
                        .text_base()
                        .text_color(MUTED)
                        .text_center(),
                    ),
            )
            .child(when(
                move || !code().is_empty(),
                move || {
                    view().w_full().rounded_2xl().bg(SIDE).py_6().child(
                        text(code)
                            .test_id(if in_sheet {
                                "add-chat-code"
                            } else {
                                "chat-code"
                            })
                            .font_family("monospace")
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_4xl()
                            .max_font_size_multiplier(|| (window().width.0 / 300.).clamp(1., 1.4))
                            .text_color(INK)
                            .text_center(),
                    )
                },
            ))
            .child(
                view()
                    .gap_3()
                    .child(
                        when(verifying, move || {
                            action_button(
                                if in_sheet {
                                    "add-chat-confirm"
                                } else {
                                    "chat-confirm"
                                },
                                i18n::pair_sas_confirm,
                                Some(ui::ICON_CHECK),
                                || ActionStyle::Primary,
                            )
                            .accessibility_label(tr(
                                "Codes match, confirm connection",
                                "验证码一致，确认连接",
                            ))
                            .accessibility_hint(i18n::pair_sas_only_if_match())
                            .on_press(move || {
                                if let Phase::Verify(value) = phase.get_untracked()
                                    && let Some(tx) = approval.replace(None)
                                {
                                    confirmed_code.set(value);
                                    phase.set(Phase::Waiting);
                                    let _ = tx.send(());
                                }
                            })
                        })
                        .otherwise(move || {
                            view().py_6().child(ui::link_progress(if waiting() {
                                28.
                            } else {
                                48.
                            }))
                        }),
                    )
                    .child(
                        action_button(
                            if in_sheet {
                                "add-chat-cancel"
                            } else {
                                "chat-cancel"
                            },
                            move || {
                                if verifying() {
                                    i18n::pair_sas_mismatch()
                                } else {
                                    i18n::cancel()
                                }
                            },
                            None,
                            move || {
                                if verifying() {
                                    ActionStyle::Ghost
                                } else {
                                    ActionStyle::Quiet
                                }
                            },
                        )
                        .on_press(move || {
                            if in_sheet {
                                self.stop_add_attempt()
                            } else {
                                self.disconnect()
                            }
                        }),
                    ),
            )
    }

    fn reconnect_view(self) -> impl IntoElement {
        let state = move || self.reconnect.get().unwrap_or_else(ReconnectState::initial);
        let direct_only = self
            .saved
            .with(|saved| saved.as_ref().is_some_and(|c| c.url.is_empty()));
        view()
            .w_full()
            .pt_12()
            .gap_8()
            .style_when(
                move || compact_layout() || self.diag_open.get(),
                |s| s.pt_2().gap_4(),
            )
            .child(pairing_art(move || self.diag_open.get()))
            .child(
                view()
                    .gap_2()
                    .child(title(|| {
                        tr("Reconnecting to your desktop…", "正在重新连接桌面端…")
                    }))
                    .child(
                        text(move || {
                            let state = state();
                            match state.last_error {
                                Some(error) if direct_only => {
                                    i18n::direct_reconnect_reason(error, state.dropped)
                                }
                                Some(error) => reconnect_reason(error, state.dropped),
                                None if direct_only => tr(
                                    "Looking for this desktop on the local network…",
                                    "正在局域网内查找桌面端…",
                                ),
                                None => tr("Connecting to relay…", "正在连接中继…"),
                            }
                        })
                        .test_id("chat-reconnect-reason")
                        .text_base()
                        .text_center()
                        .text_color(MUTED)
                        .accessibility_live_region(|| LiveRegion::Polite),
                    )
                    .child(
                        text(move || reconnect_progress(state().attempt, state().retry_ms))
                            .test_id("chat-reconnect-detail")
                            .text_sm()
                            .text_center()
                            .text_color(MUTED),
                    ),
            )
            .child(
                when(move || self.diag_open.get(), move || self.recent_activity())
                    .otherwise(|| view().py_4().child(ui::link_progress(48.))),
            )
            .child(
                view()
                    .gap_2()
                    .child(
                        action_button(
                            "chat-retry-now",
                            || tr("Retry now", "立即重试"),
                            Some(ui::ICON_RETRY),
                            move || {
                                if state().retry_ms == 0 {
                                    ActionStyle::Quiet
                                } else {
                                    ActionStyle::Primary
                                }
                            },
                        )
                        .disabled(move || state().retry_ms == 0)
                        .disabled_style(|s| s.opacity(1.))
                        .on_press(move || self.retry_now()),
                    )
                    .child(
                        action_button(
                            "chat-reconnect-log-toggle",
                            move || {
                                if self.diag_open.get() {
                                    tr("Hide recent activity", "收起最近日志")
                                } else {
                                    tr("Show recent activity", "查看最近日志")
                                }
                            },
                            None,
                            || ActionStyle::Ghost,
                        )
                        .expanded(move || Some(self.diag_open.get()))
                        .on_press(move || self.diag_open.update(|open| *open = !*open)),
                    )
                    .child(
                        action_button(
                            "chat-forget",
                            || tr("Unpair desktop…", "解除配对…"),
                            None,
                            || ActionStyle::Danger,
                        )
                        .on_press(move || self.confirm_forget()),
                    ),
            )
    }

    fn recent_activity(self) -> impl IntoElement {
        view()
            .w_full()
            .rounded_2xl()
            .bg(SIDE)
            .px_4()
            .py_2()
            .gap_2()
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        text(|| tr("Recent activity", "最近日志"))
                            .flex_1()
                            .min_w_0()
                            .text_base()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(INK),
                    )
                    .child(
                        icon_control("chat-reconnect-copy-log")
                            .accessibility_label(move || {
                                Some(SharedString::from(if self.diag_copied.get() {
                                    tr("Copied", "已复制")
                                } else {
                                    tr("Copy recent activity", "复制最近日志")
                                }))
                            })
                            .disabled(move || self.diag.with(Vec::is_empty))
                            .on_press(move || self.copy_diag())
                            .child(
                                when(self.diag_copied, || icon(ui::ICON_CHECK, 20., GREEN))
                                    .otherwise(|| icon(ui::ICON_COPY_LOG, 20., MUTED)),
                            ),
                    ),
            )
            .child(view().h(px(1.)).bg(BORDER))
            .child(dynamic(move || {
                let entries = self.diag.get();
                let empty = entries.is_empty();
                view()
                    .gap_2()
                    .pb_2()
                    .when(empty, |s| {
                        s.child(
                            text(|| tr("No activity yet.", "暂无记录。"))
                                .text_sm()
                                .text_color(MUTED),
                        )
                    })
                    .children(entries.into_iter().map(|entry| {
                        view()
                            .flex_row()
                            .gap_3()
                            .style_when(|| font_scale() > 1.3, |s| s.flex_col().gap_1())
                            .child(
                                text(entry.time)
                                    .font_family("monospace")
                                    .text_sm()
                                    .text_color(MUTED),
                            )
                            .child(
                                text(entry.event.describe())
                                    .min_w_0()
                                    .flex_shrink(1.)
                                    .selectable(true)
                                    .text_sm()
                                    .text_color(INK),
                            )
                    }))
            }))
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
            self.add_error.set(i18n::pairings_locked().into());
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
                self.add_error.set(i18n::invitation_error(&ticket).into());
                return;
            }
        };
        let relay = invite.relay.clone().unwrap_or_default();
        let direct_only = invite.relay.is_none();
        let Some(identity) = self.devices.with_untracked(|d| d.phone_identity()) else {
            self.add_error.set(i18n::pairings_locked().into());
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
                let result = tokio::select! {
                    biased;
                    // stop_add_attempt already cleared this attempt. Never clear a later attempt here.
                    _ = &mut stop => return,
                    result = probe::phone_pair(&ticket, &identity, token.as_deref(), |code, tx| {
                        self.add_approval.replace(Some(tx));
                        self.add_phase.set(Phase::Verify(code));
                    }) => result,
                };
                self.add_cancel.replace(None);
                self.add_approval.replace(None);
                self.add_phase.set(Phase::Offline);
                match result {
                    Ok((new_link, credentials)) => {
                        self.add_open.set(false);
                        self.switch(Target::Paired(Box::new((new_link, credentials))));
                    }
                    Err(err) => {
                        let message = if direct_only {
                            i18n::direct_link_error(err)
                        } else {
                            link_error(err)
                        };
                        self.add_error.set(message.to_owned());
                    }
                }
            });
        });
    }

    pub(super) async fn run_fresh_link(self, link: probe::Phone, credentials: Credentials) {
        self.restore_drafts_only();
        self.phase.set(Phase::Online);
        self.check_permission(false);
        let (cancel, mut stop) = oneshot::channel();
        self.cancel.replace(Some(cancel));
        self.drive(Some(link), credentials, &mut stop).await;
    }

    pub(super) fn add_desktop_sheet(self) -> impl IntoElement {
        let presentation = if nsh_core::element::os() == Os::Ios {
            ModalPresentation::PageSheet
        } else {
            ModalPresentation::FullScreen
        };
        when(self.add_open, move || {
            dialog()
                .test_id("add-desktop-sheet")
                .label(tr("Add desktop", "添加电脑"))
                .presentation(presentation)
                .animation(if reduce_motion() {
                    ModalAnimation::None
                } else {
                    ModalAnimation::Slide
                })
                .close_on_swipe(true)
                .close_on_escape(true)
                .on_cancel(move || self.close_add())
                .flex_1()
                .w_full()
                .bg(PAPER)
                .child(nav_stack().flex_1().w_full().child(self.add_desktop_page()))
        })
    }

    fn add_desktop_page(self) -> NavPage {
        header_style(
            nav_page()
                .title(tr("Add desktop", "添加电脑"))
                .header_back_visible(false)
                .header_right_system_item(HeaderSystemItem::Close)
                .header_right(ui::close_icon_button(
                    "add-desktop-cancel",
                    i18n::cancel(),
                    move || self.close_add(),
                ))
                .child(
                    view()
                        .flex_1()
                        .w_full()
                        .bg(PAPER)
                        .px_safe_area()
                        .pb_keyboard()
                        .child(self.pairing_form(true)),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::{ColorScheme, EngineConfig};
    use nsh_testing::{Headless, windowed_root};

    #[component]
    fn Compare() -> impl IntoElement {
        let chat = Chat::new(signal(vec![Route::Home]));
        let (tx, rx) = oneshot::channel();
        chat.add_approval.replace(Some(tx));
        chat.add_phase.set(Phase::Verify("A1B2 C3D4".into()));
        let received = signal(false);
        spawn(async move {
            received.set(rx.await.is_ok());
        });
        view()
            .flex_1()
            .child(chat.pairing_form(true))
            .child(when(received, || text("Confirmed")))
    }

    #[test]
    fn add_verification_keeps_the_actual_code_until_cancelled() -> Result<(), String> {
        let mut cfg = EngineConfig::new(windowed_root::<Compare>());
        cfg.viewport = Size::new(px(320.), px(640.));
        cfg.environment.font_scale = 1.6;
        cfg.environment.color_scheme = ColorScheme::Dark;
        cfg.environment.reduce_motion = true;
        let mut app = Headless::start(cfg).unwrap();
        app.wait_for("id:add-chat-code")?;
        let code = app.screen().layout("id:add-chat-code")?.unwrap();
        assert!(!code.clipped && code.bounds.size.height < px(64.));
        app.press("id:add-chat-confirm")?;
        app.wait_for("Confirmed")?;
        app.wait_for("Confirm on your computer")?;
        assert!(app.shows("A1B2 C3D4"));
        assert!(!app.screen().matches("id:add-chat-confirm")?);
        app.press("id:add-chat-cancel")?;
        app.wait_for("id:add-invite")?;
        assert!(!app.shows("A1B2 C3D4"));
        Ok(())
    }

    #[test]
    fn scan_paste_and_connect_share_edges_and_guide_replaces_art() -> Result<(), String> {
        let mut cfg = EngineConfig::new(windowed_root::<crate::RustShell>());
        cfg.viewport = Size::new(px(390.), px(844.));
        cfg.environment.safe_area.top = px(59.);
        cfg.environment.safe_area.bottom = px(34.);
        cfg.environment.reduce_motion = true;
        let mut app = Headless::start(cfg).unwrap();
        app.wait_for("id:chat-scan-qr")?;
        let bounds = |s| app.screen().layout(s).unwrap().unwrap().bounds;
        let scan = bounds("id:chat-scan-qr");
        let input = bounds("id:chat-invite-field");
        let connect = bounds("id:chat-connect");
        let art = bounds("id:pairing-art");
        assert!(art.size.height >= px(128.) && art.bottom() < scan.origin.y);
        assert_eq!(art.center().x, scan.center().x);
        assert!(scan.bottom() <= input.origin.y && input.bottom() <= connect.origin.y);
        for edge in [input, connect] {
            assert_eq!(scan.origin.x, edge.origin.x);
            assert_eq!(scan.right(), edge.right());
        }
        assert!(bounds("id:chat-guide-toggle").bottom() <= px(810.));
        assert!(bounds("id:chat-paste").size.width >= px(48.));
        app.press("id:chat-guide-toggle")?;
        app.wait_for("Choose Generate pairing code on your computer.")?;
        assert!(!app.screen().matches("id:pairing-art")?);
        app.press("id:chat-guide-toggle")?;
        app.wait_for("id:pairing-art")?;
        app.set_clipboard(Some("not a valid invitation".into()));
        app.press("id:chat-paste")?;
        app.wait_for("id:chat-error")?;
        app.press("id:chat-clear")?;
        assert!(!app.screen().matches("id:chat-error")?);
        Ok(())
    }
}
