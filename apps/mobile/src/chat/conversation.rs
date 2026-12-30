use super::*;
use crate::ui::{ICON_SHIELD_CHECK, feedback_ms as feedback, loading, process::chat_button};

const CLOCK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M12 6v6l4 2"/></svg>"#;
const EYE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M2 12Q12-4 22 12 12 28 2 12ZM15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0"/></svg>"#;

impl Chat {
    fn decision_button(self, decision: Decision) -> impl IntoElement {
        let (id, label, fill, ink) = match decision {
            Decision::AllowOnce => (
                "chat-allow-once",
                tr("Allow once", "允许一次"),
                BLUE_BUTTON,
                BUTTON_TEXT,
            ),
            Decision::Deny => ("chat-deny", tr("Deny", "拒绝"), DANGER_BG, RED),
            Decision::AllowAlways => (
                "chat-allow-always",
                tr("Allow for this session", "本次会话始终允许"),
                AdaptiveColor::TRANSPARENT,
                MUTED,
            ),
        };
        chat_button(id)
            .when(decision == Decision::AllowAlways, |b| b.w_full())
            .when(decision != Decision::AllowAlways, |b| {
                b.flex_1()
                    .flex_grow(if decision == Decision::Deny { 1. } else { 1.55 })
            })
            .justify_center()
            .px_2()
            .py_2()
            .rounded(px(14.))
            .bg(fill)
            .when(decision != Decision::AllowAlways, |b| {
                b.hover(move |s| s.bg(fill).opacity(0.92))
                    .active(move |s| s.bg(fill).opacity(0.8))
            })
            .disabled(move || self.pending.get() || self.phase.get() != Phase::Online)
            .on_press(move || self.respond(decision))
            .child(
                text(label)
                    .text_base()
                    .text_center()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ink),
            )
    }

    fn approval_panel(self) -> impl IntoElement {
        when(
            move || self.interaction.with(Option::is_some),
            move || {
                view()
                    .test_id("chat-approval-panel")
                    .mx(px(2.))
                    .rounded(px(20.))
                    .bg(PANEL)
                    .border(px(1.5))
                    .border_color(FOCUS)
                    .px_4()
                    .pt_4()
                    .pb_2()
                    .gap_2()
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .pb_2()
                            .child(icon(ICON_SHIELD_CHECK, 22., BLUE))
                            .child(
                                text(move || {
                                    self.interaction.with(|i| match i {
                                        Some(Interaction::Approval { tool, .. }) => {
                                            i18n::approval_title(tool)
                                        }
                                        None => String::new(),
                                    })
                                })
                                .role(AccessibilityRole::Header)
                                .accessibility_live_region(|| nsh_core::LiveRegion::Polite)
                                .flex_1()
                                .min_w_0()
                                .text_size(px(17.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(INK),
                            ),
                    )
                    .child(
                        view()
                            .test_id("chat-approval-summary")
                            .w_full()
                            .rounded(px(10.))
                            .bg(SIDE)
                            .px_3()
                            .py_3()
                            .mb_2()
                            .child(
                                text(move || match self.interaction.get() {
                                    Some(Interaction::Approval { summary, .. }) => summary,
                                    None => String::new(),
                                })
                                .selectable(true)
                                .font_family("monospace")
                                .text_sm()
                                .line_height(px(21.))
                                .text_color(INK),
                            ),
                    )
                    .child(
                        view()
                            .w_full()
                            .flex_row()
                            .gap(px(10.))
                            .child(self.decision_button(Decision::Deny))
                            .child(self.decision_button(Decision::AllowOnce)),
                    )
                    .child(when(
                        move || self.capabilities.with(|c| c.allow_always),
                        move || self.decision_button(Decision::AllowAlways),
                    ))
            },
        )
    }

    fn queued_panel(self) -> impl IntoElement {
        when(
            move || !self.queued.with(Vec::is_empty),
            move || {
                view()
                    .test_id("chat-queued")
                    .w_full()
                    .gap_2()
                    .rounded_2xl()
                    .bg(SIDE)
                    .px_4()
                    .py_3()
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(icon(CLOCK, 20., BLUE))
                            .child(
                                text(move || i18n::queued_title(self.queued.with(Vec::len)))
                                    .accessibility_live_region(|| nsh_core::LiveRegion::Polite)
                                    .flex_1()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(INK),
                            ),
                    )
                    .child(text(i18n::queued_hint).text_sm().text_color(MUTED))
                    .child(each(
                        move || {
                            self.queued
                                .with(|queue| queue.iter().cloned().enumerate().collect::<Vec<_>>())
                        },
                        |entry: &(usize, String)| entry.0,
                        move |entry, _| {
                            view()
                                .w_full()
                                .flex_row()
                                .gap_2()
                                .child(view().size(px(4.)).rounded_full().bg(BLUE).mt(px(8.)))
                                .child(
                                    text(move || entry.with(|(_, body)| body.clone()))
                                        .flex_1()
                                        .min_w_0()
                                        .selectable(true)
                                        .text_size(px(15.))
                                        .line_height(px(20.))
                                        .text_color(INK),
                                )
                        },
                    ))
            },
        )
    }

    fn read_only_panel(self) -> impl IntoElement {
        view()
            .test_id("chat-read-only")
            .mx_1()
            .rounded(px(18.))
            .bg(SIDE)
            .p_4()
            .gap_3()
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .child(icon(EYE, 20., MUTED))
                    .child(
                        text(|| tr("Read only", "只读"))
                            .text_base()
                            .text_color(INK)
                            .font_weight(FontWeight::MEDIUM),
                    ),
            )
            .child(
                text(|| request_error(Problem::ReadOnly))
                    .text_size(px(15.))
                    .line_height(px(20.))
                    .text_color(MUTED),
            )
    }

    fn permission_panel(self) -> impl IntoElement {
        let notice = computed(move || {
            self.controls.with(|c| {
                i18n::permission_notice(&c.permission_mode, !c.permission_modes.is_empty())
            })
        });
        when(
            move || notice.get().is_some(),
            move || {
                let content = move || {
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .min_h(px(72.))
                        .px_4()
                        .py_3()
                        .child(icon(ICON_SHIELD_CHECK, 20., BLUE))
                        .child(
                            text(move || notice.get().unwrap_or_default())
                                .test_id("chat-permission-notice")
                                .accessibility_live_region(|| nsh_core::LiveRegion::Polite)
                                .flex_1()
                                .min_w_0()
                                .text_size(px(15.))
                                .line_height(px(20.))
                                .text_color(INK),
                        )
                };
                when(
                    move || self.has_controls(),
                    move || {
                        chat_button("chat-permission-details")
                            .rounded_2xl()
                            .bg(ACCENT_TINT)
                            .accessibility_hint(tr("Session controls", "会话控制"))
                            .on_press(move || self.open_controls())
                            .child(content())
                    },
                )
                .otherwise(move || view().rounded_2xl().bg(ACCENT_TINT).child(content()))
            },
        )
    }

    fn open_controls(self) {
        dismiss_keyboard();
        self.sheet_open.set(true);
    }

    fn writable(self) -> bool {
        self.current
            .with(|s| s.as_ref().is_some_and(|s| s.writable))
    }

    fn running(self) -> bool {
        self.current.with(|s| {
            s.as_ref()
                .is_some_and(|s| matches!(s.status, Status::Running | Status::Approval))
        })
    }

    fn waiting_files(self) -> bool {
        !self.attachments.with(Vec::is_empty) && self.running()
    }

    fn show_turn_waiting(self) -> bool {
        self.sending.get()
            || (self
                .current
                .with(|s| s.as_ref().is_some_and(|s| s.status == Status::Running))
                && !self.messages.with(|messages| {
                    messages.iter().any(|m| match m {
                        Message::Assistant { streaming, .. }
                        | Message::Thinking { streaming, .. } => *streaming,
                        Message::Tool { status, .. } => *status == ToolStatus::Running,
                        _ => false,
                    })
                }))
    }

    fn loading_conversation(self) -> bool {
        self.current.with(|s| {
            s.as_ref()
                .is_some_and(|s| s.status == Status::Loading || s.title.is_empty())
        }) && self.messages.with(Vec::is_empty)
    }

    fn empty_conversation(self) -> impl IntoElement {
        when(
            move || self.loading_conversation(),
            || {
                loading::conversation_loading("chat-conversation-loading", || {
                    tr("Loading conversation…", "正在加载会话…")
                })
            },
        )
        .otherwise(move || {
            view()
                .w_full()
                .items_center()
                .px_8()
                .gap_6()
                .pt(move || px(((window().height.0 - keyboard_height().0) * 0.2).min(176.)))
                .child(rows::agent_mark(self, 54.))
                .child(
                    text(move || {
                        if self.phase.get() != Phase::Online
                            && self.current.with(Option::is_some)
                            && self.messages.with(Vec::is_empty)
                        {
                            tr("No saved messages", "没有已保存的消息")
                        } else if self.writable() {
                            tr("Start a session", "开始会话")
                        } else {
                            i18n::no_messages()
                        }
                    })
                    .role(AccessibilityRole::Header)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_2xl()
                    .text_color(INK)
                    .text_center(),
                )
                .child(when(
                    move || self.writable(),
                    move || {
                        text(move || {
                            if self.phase.get() != Phase::Online
                                && self.current.with(Option::is_some)
                                && self.messages.with(Vec::is_empty)
                            {
                                return tr(
                                    "Open this session while connected to save its messages.",
                                    "连接桌面端后打开此会话即可保存消息。",
                                )
                                .to_owned();
                            }
                            let workspace = self.workspace.get();
                            if workspace.is_empty() {
                                return tr(
                                    "Send a message to start this session.",
                                    "发送消息，开始这次会话。",
                                )
                                .to_owned();
                            }
                            let desktop = self.active_desktop_label();
                            if i18n::chinese() {
                                format!("消息将在 {desktop} 的 {workspace} 工作区中执行。")
                            } else {
                                format!("Your message will run in {workspace} on {desktop}.")
                            }
                        })
                        .text_base()
                        .line_height(px(23.))
                        .text_color(MUTED)
                        .text_center()
                    },
                ))
                .child(self.draft_selectors())
                .child(when(
                    move || {
                        self.phase.get() == Phase::Online && self.writable() && self.has_controls()
                    },
                    move || {
                        chat_button("chat-empty-controls")
                            .flex_row()
                            .justify_center()
                            .gap_2()
                            .px_4()
                            .py_2()
                            .bg(PANEL)
                            .border_1()
                            .border_color(OUTLINE)
                            .on_press(move || self.open_controls())
                            .child(icon(ICON_SLIDERS, 20., INK))
                            .child(
                                text(|| tr("Session controls", "会话控制"))
                                    .text_base()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(INK),
                            )
                    },
                ))
        })
    }

    fn timeline(self) -> impl IntoElement {
        list(
            move || self.timeline_rows.with(Vec::len),
            move |at| {
                let row = computed(move || {
                    self.timeline_rows
                        .with(|rows| rows.get(at.index()).copied())
                });
                rows::timeline_row(self, row)
            },
        )
        .key_at(move |index| {
            self.timeline_rows
                .with(|rows| rows.get(index).map(|row| row.id))
        })
        .header(
            view()
                .w_full()
                .pt_4()
                .child(when(
                    move || self.loading_older.get() && self.pending.get(),
                    || {
                        view()
                            .items_center()
                            .py_3()
                            .child(loading::loading_status("chat-history-loading", || {
                                tr("Loading earlier messages…", "正在加载更早消息…").to_owned()
                            }))
                    },
                ))
                .child(when(
                    move || self.current.with(|s| s.as_ref().is_some_and(|s| s.pinned)),
                    || {
                        view()
                            .test_id("chat-pinned")
                            .flex_row()
                            .px_5()
                            .min_h(px(42.))
                            .gap_2()
                            .items_center()
                            .child(icon(controls::PIN, 18., BLUE))
                            .child(
                                text(|| tr("Pinned", "已置顶"))
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(BLUE),
                            )
                    },
                )),
        )
        .footer(when(
            move || self.show_turn_waiting(),
            move || {
                view().w_full().px_5().py_3().child(loading::loading_status(
                    "chat-turn-waiting",
                    move || {
                        if self.sending.get() {
                            tr("Sending…", "正在发送…").to_owned()
                        } else {
                            tr("Working…", "处理中…").to_owned()
                        }
                    },
                ))
            },
        ))
        .on_load_more_at_start(move || self.load_older())
        .estimated_item_size(px(104.))
        .test_id("chat-timeline")
        .element_ref(&self.timeline)
        .initial_scroll_at_end()
        .follow_end(move || (!self.opening_disclosure.get()).then_some(px(96.)))
        .follow_end_animated(move || self.follow_animated.get() && !reduce_motion())
        .on_content_size_change(move |_: &Size<Points>| {
            if !self.follow_animated.get_untracked() && !self.messages.with_untracked(Vec::is_empty)
            {
                self.follow_animated.set(true);
            }
        })
        .flex_1()
        .min_h_0()
        .w_full()
        .empty(self.empty_conversation())
    }

    fn draft_input(self, picker: skills::Picker) -> impl IntoElement {
        input()
            .test_id("chat-input")
            .label(move || tr("Message", "消息"))
            .placeholder(move || {
                if self.voice.active.get() {
                    tr("Speak now…", "请说话…")
                } else if self.interaction.with(Option::is_some) {
                    tr("Review request…", "请审核请求…")
                } else if self.running() && self.capabilities.with(|c| c.queue) {
                    tr("Queue a message…", "输入下一条消息…")
                } else {
                    tr("Message…", "输入消息…")
                }
            })
            .placeholder_color(|| color(MUTED))
            .caret_color(|| color(FOCUS))
            .value(move || self.draft.get())
            .auto_capitalize(AutoCapitalize::None)
            .auto_correct(false)
            .element_ref(&picker.input)
            .on_focus(move || picker.focused.set(true))
            .on_blur(move || picker.focused.set(false))
            .on_change(move |s: &str| {
                if self.voice.active.get() && s != self.draft.get_untracked() {
                    let caret = picker
                        .caret
                        .get_untracked()
                        .unwrap_or_else(|| s.encode_utf16().count() as u32);
                    self.voice.on_manual_edit(s, caret);
                }
                picker.changed(s);
            })
            .on_selection_change(move |s: &Selection| {
                let caret = (s.start == s.end).then_some(s.end);
                picker.caret.set(caret);
                self.draft_caret.replace(caret);
            })
            .on_key_press(move |key: &str| {
                if key == "Escape" && self.voice.active.get() {
                    self.cancel_voice();
                }
            })
            .on_composition_change(move |e: &Composition| picker.composing.set(e.composing))
            .submit_behavior(move || {
                if picker.has_matches() {
                    SubmitBehavior::Submit
                } else {
                    SubmitBehavior::Newline
                }
            })
            .on_submit(move |_: &str| picker.accept())
            .on_content_size_change(move |size: &Size<Points>| {
                self.composer_height
                    .set((size.height.min(px(140.)) + px(20.)).max(px(44.)));
            })
            .multiline(true)
            .flex_1()
            .min_w_0()
            .h(move || self.composer_height.get())
            .px(move || {
                if self.voice.active.get() {
                    px(0.)
                } else {
                    px(12.)
                }
            })
            .py(px(10.))
            .text_color(INK)
            .text_base()
            .line_height(px(23.))
    }

    fn composer_tools(self) -> impl IntoElement {
        let attach = move || self.capabilities.with(|c| c.attachments);
        when(
            move || !self.voice.active.get() && (self.has_controls() || attach()),
            move || {
                view()
                    .flex_none()
                    .flex_row()
                    .items_center()
                    .child(when(
                        move || self.has_controls(),
                        move || {
                            chat_button("chat-controls")
                                .size(px(48.))
                                .rounded_full()
                                .justify_center()
                                .selected(self.sheet_open)
                                .selected_style(|s| s.bg(QUIET))
                                .accessibility_label(tr("Session controls", "会话控制"))
                                .on_press(move || self.open_controls())
                                .child(icon(ICON_SLIDERS, 21., MUTED))
                        },
                    ))
                    .child(when(attach, move || {
                        chat_button("chat-attach")
                            .size(px(48.))
                            .rounded_full()
                            .justify_center()
                            .selected(self.attach_sheet_open)
                            .selected_style(|s| s.bg(QUIET))
                            .disabled(move || {
                                self.pending.get()
                                    || self.picking.get()
                                    || self.attachments.with(Vec::len) >= MAX_ATTACHMENTS
                            })
                            .accessibility_label(tr("Attach files and images", "添加文件和图片"))
                            .on_press(move || {
                                dismiss_keyboard();
                                self.attach_sheet_open.set(true);
                            })
                            .child(icon(ICON_PLUS, 22., INK))
                    }))
                    .child(view().w(px(1.)).h(px(22.)).bg(BORDER))
            },
        )
    }

    fn composer_action(self) -> impl IntoElement {
        let empty = move || {
            self.draft.with(|s| s.trim().is_empty()) && self.attachments.with(Vec::is_empty)
        };
        let stop = move || {
            self.capabilities.with(|c| c.stop)
                && self.running()
                && (empty() || self.waiting_files())
        };
        let queue_mode = move || self.running() && self.capabilities.with(|c| c.queue);
        let enabled = move || {
            !self.pending.get()
                && !self.picking.get()
                && !empty()
                && !self.waiting_files()
                && self.phase.get() == Phase::Online
                && self.writable()
                && (self
                    .current
                    .with(|s| s.as_ref().is_some_and(|s| s.status == Status::Idle))
                    || queue_mode())
        };
        let action = |id| {
            chat_button(id)
                .size(px(48.))
                .flex_none()
                .rounded_full()
                .justify_center()
                .hover(|s| s.opacity(0.9))
                .active(|s| s.opacity(0.72))
        };
        let disc = |primary: bool| {
            view()
                .size(px(44.))
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(if primary { BLUE_BUTTON } else { QUIET })
        };
        when(
            move || !self.voice.active.get(),
            move || {
                when(stop, move || {
                    action("chat-stop")
                        .accessibility_label(tr("Stop", "停止"))
                        .disabled(move || self.pending.get() || self.phase.get() != Phase::Online)
                        .on_press(move || self.stop())
                        .child(disc(true).child(icon(ICON_STOP, 22., BUTTON_TEXT)))
                })
                .otherwise(move || {
                    when(empty, move || {
                        action("chat-voice-start")
                            .accessibility_label(tr("Voice input", "语音输入"))
                            .on_press(move || self.start_voice())
                            .child(disc(false).child(icon(voice::ICON_MIC, 22., INK)))
                    })
                    .otherwise(move || {
                        action("chat-send")
                            .accessibility_label(move || {
                                Some(SharedString::from(if queue_mode() {
                                    tr("Queue", "排队")
                                } else {
                                    tr("Send", "发送")
                                }))
                            })
                            .disabled(move || !enabled())
                            .busy(self.sending)
                            .disabled_style(|s| s.opacity(1.))
                            .on_press(move || self.send())
                            .child(
                                disc(true)
                                    .transition_colors()
                                    .duration(feedback)
                                    .ease_out()
                                    .bg(move || {
                                        if enabled() || self.sending.get() {
                                            BLUE_BUTTON
                                        } else {
                                            QUIET
                                        }
                                    })
                                    .child(
                                        when(self.sending, || {
                                            loading::signal_mark(22., BUTTON_TEXT, true)
                                        })
                                        .otherwise(
                                            move || {
                                                dynamic(move || {
                                                    let mark = if queue_mode() {
                                                        ICON_LIST_PLUS
                                                    } else {
                                                        ICON_ARROW_UP
                                                    };
                                                    icon(mark, 22., move || {
                                                        if enabled() { BUTTON_TEXT } else { MUTED }
                                                    })
                                                })
                                            },
                                        ),
                                    ),
                            )
                    })
                })
            },
        )
    }

    fn composer(self) -> impl IntoElement {
        let picker = skills::Picker::new(self);
        self.voice_input_ref.replace(Some(picker.input));
        self.voice.input_ref.replace(Some(picker.input));
        let active = self.voice.active;
        view().w_full().gap_3().child(picker.panel()).child(
            view()
                .test_id("chat-composer")
                .w_full()
                .bg(PANEL)
                .rounded(px(24.))
                .border(px(1.25))
                .transition_colors()
                .duration(feedback)
                .ease_out()
                .border_color(move || {
                    if active.get() || picker.focused.get() {
                        FOCUS
                    } else {
                        OUTLINE
                    }
                })
                .focus_within(|s| s.border_color(FOCUS))
                .pl(move || if active.get() { px(20.) } else { px(2.) })
                .pr(move || if active.get() { px(16.) } else { px(6.) })
                .min_h(px(64.))
                .justify_center()
                .py(move || if active.get() { px(12.) } else { px(6.) })
                .child(self.recording_status())
                // Preserve a single native field and its selection while the toolbar changes around it.
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .child(self.composer_tools())
                        .child(self.draft_input(picker))
                        .child(self.composer_action()),
                )
                .child(self.recording_actions()),
        )
    }

    fn file_status(self) -> impl IntoElement {
        when(
            move || {
                self.upload.get().is_some()
                    || self.waiting_files()
                    || self.picking.get()
                    || (self.phase.get() != Phase::Online && !self.messages_from_cache.get())
            },
            move || {
                text(move || match self.upload.get() {
                    Some(percent) => i18n::upload_status(percent),
                    None if self.phase.get() != Phase::Online => {
                        tr("Reconnecting…", "正在重连…").into()
                    }
                    None if self.picking.get() => tr("Preparing files…", "正在准备附件…").into(),
                    None => tr(
                        "Send attachments when the reply finishes.",
                        "回复结束后即可发送附件。",
                    )
                    .into(),
                })
                .accessibility_live_region(|| nsh_core::LiveRegion::Polite)
                .text_sm()
                .text_color(MUTED)
            },
        )
    }

    fn notices(self) -> impl IntoElement {
        // An unbounded approval command or queue must not push the editable field off screen.
        scroll()
            .test_id("chat-notices")
            .keyboard_taps(KeyboardTaps::Handled)
            .w_full()
            .flex_shrink(1.)
            .min_h_0()
            .max_h(move || px(((window().height.0 - keyboard_height().0) * 0.46).max(96.)))
            .child(
                view()
                    .w_full()
                    .gap_3()
                    .child(self.queued_panel())
                    .child(self.approval_panel())
                    .child(when(
                        move || !self.error.with(String::is_empty),
                        move || self.error_view(),
                    ))
                    .child(when(
                        move || {
                            !self.writable()
                                && !self.loading_conversation()
                                && self.error.with(String::is_empty)
                        },
                        move || self.read_only_panel(),
                    ))
                    .child(when(
                        move || self.writable(),
                        move || {
                            view()
                                .w_full()
                                .gap_3()
                                .child(self.permission_panel())
                                .child(self.attachment_strip())
                                .child(self.file_status())
                                .child(self.voice_notice())
                        },
                    )),
            )
    }

    pub(super) fn conversation(self) -> impl IntoElement {
        view()
            .w_full()
            .flex_1()
            .min_h_0()
            .bg(PAPER)
            .child(when(
                move || self.truncated.get(),
                || {
                    view().w_full().items_center().pt_2().child(
                        text(|| tr("Some message text was clipped.", "部分消息内容已截断。"))
                            .text_sm()
                            .text_color(MUTED),
                    )
                },
            ))
            .child(when(
                move || self.messages_from_cache.get() && self.phase.get() != Phase::Online,
                || {
                    view()
                        .w_full()
                        .bg(SIDE)
                        .items_center()
                        .px(px(16.))
                        .py_2()
                        .child(
                            text(|| {
                                tr(
                                    "Showing saved messages · Reconnecting…",
                                    "正在显示已保存的消息 · 正在重连…",
                                )
                            })
                            .test_id("chat-offline-messages")
                            .text_sm()
                            .text_color(MUTED),
                        )
                },
            ))
            .child(self.timeline())
            .child(self.previews.overlay())
            .child(
                view()
                    .w_full()
                    .px(px(14.))
                    .gap_3()
                    .child(self.notices())
                    .child(when(move || self.writable(), move || self.composer())),
            )
            .child(
                sheet()
                    .open(move || Some(self.attach_sheet_open.get()))
                    .on_open_change(move |event: &SheetEvent| {
                        if let SheetEvent::OpenChange(open, _) = event {
                            self.attach_sheet_open.set(*open);
                        }
                    })
                    .on_close(move || self.open_pending_picker())
                    .close_on_swipe(true)
                    .accessibility_label(tr("Add an attachment", "添加附件"))
                    .backdrop_style(|s| s.bg(VIEWER.opacity(0.46)))
                    .child(self.attachment_sheet()),
            )
            .child(
                sheet()
                    .open(move || Some(self.sheet_open.get()))
                    .on_open_change(move |event: &SheetEvent| {
                        if let SheetEvent::OpenChange(open, _) = event {
                            self.sheet_open.set(*open);
                        }
                    })
                    .close_on_swipe(true)
                    .accessibility_label(tr("Session controls", "会话控制"))
                    .backdrop_style(|s| s.bg(VIEWER.opacity(0.46)))
                    .child(self.session_sheet()),
            )
            .child(self.draft_picker_sheet())
    }
}

#[cfg(test)]
mod voice_input_tests {
    static VOICE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    use super::*;
    use nsh_engine::EngineConfig;
    use nsh_testing::Headless;
    use probe::app::Capabilities;

    #[component]
    fn VoiceFixture() -> impl IntoElement {
        let chat = Chat::new(signal(vec![Route::Home]));
        chat.phase.set(Phase::Online);
        chat.current.set(Some(Session {
            id: 7,
            title: "Voice".into(),
            agent: "Fake".into(),
            agent_id: None,
            last_message: None,
            status: Status::Idle,
            writable: true,
            pinned: false,
            draft: false,
            updated_at_ms: None,
        }));
        chat.capabilities.set(Capabilities {
            attachments: true,
            ..Default::default()
        });
        view().flex_1().child(chat.conversation())
    }

    fn start_with_speech_fake() -> Headless {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<VoiceFixture>());
        config.viewport = Size::new(px(390.), px(844.));
        config.ui_sets = vec![nsh_extra::registry()];
        Headless::start(config).unwrap()
    }

    #[test]
    fn empty_draft_shows_mic_and_send_slot_keeps_toolbar_compact() -> Result<(), String> {
        let _g = VOICE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut app = start_with_speech_fake();
        app.wait_for("id:chat-input")?;
        assert!(
            app.screen().matches("id:chat-voice-start")?,
            "{:?}",
            app.screen().texts()
        );
        assert!(!app.screen().matches("id:chat-send")?);
        let composer = app.screen().layout("id:chat-composer")?.unwrap().bounds;
        assert_eq!(composer.origin.x, px(14.));
        assert_eq!(composer.size.width, px(362.));
        assert!((composer.size.height.0 - 64.).abs() <= 1., "{composer:?}");
        let mic = app.screen().layout("id:chat-voice-start")?.unwrap().bounds;
        assert_eq!(mic.size, Size::new(px(48.), px(48.)));
        app.press("id:chat-voice-start")?;
        app.wait_for("id:chat-voice-cancel")?;
        app.wait_for("id:chat-voice-finish")?;
        assert!(
            app.screen().matches("id:chat-input")?,
            "input layout: {:?}",
            app.screen().layout("id:chat-input")?
        );
        assert!(!app.screen().matches("id:chat-voice-start")?);
        assert!(!app.screen().matches("id:chat-attach")?);
        app.set_viewport(Size::new(px(320.), px(640.)))?;
        let input = app.screen().layout("id:chat-input")?.unwrap().bounds;
        assert!(
            app.screen()
                .layout("id:chat-voice-status")?
                .unwrap()
                .bounds
                .bottom()
                <= input.origin.y
        );
        for selector in [
            "id:chat-voice-cancel",
            "id:chat-voice-finish",
            "id:chat-input",
        ] {
            let rect = app
                .screen()
                .layout(selector)?
                .unwrap_or_else(|| panic!("missing {selector}"));
            assert!(
                rect.bounds.origin.x.0 >= 0.0,
                "{selector} starts left of screen: {rect:?}"
            );
            assert!(
                rect.bounds.right().0 <= 320.5,
                "{selector} overflows 320 pt screen: {rect:?}"
            );
            if selector != "id:chat-input" {
                assert!(
                    input.bottom() <= rect.bounds.origin.y && rect.bounds.size.height >= px(48.)
                );
            }
        }
        app.call_fake("nsh-extra/speech", "hear", &["帮我".into()])?;
        app.press("id:chat-voice-cancel")?;
        app.wait_for("id:chat-input")?;
        assert_eq!(app.screen().input_text("id:chat-input")?, Some(""));
        assert!(
            app.screen().matches("id:chat-voice-start")?,
            "{:?}",
            app.screen().texts()
        );
        Ok(())
    }

    #[test]
    fn dictated_text_streams_into_draft_and_switches_mic_to_send() -> Result<(), String> {
        let _g = VOICE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut app = start_with_speech_fake();
        app.wait_for("id:chat-input")?;
        app.type_text("id:chat-input", "Prefix")?;
        app.wait_for("id:chat-send")?;
        assert!(!app.screen().matches("id:chat-voice-start")?);
        app.press("id:chat-attach")?;
        app.wait_for("id:chat-voice-sheet")?;
        app.press("id:chat-voice-sheet")?;
        app.wait_for("id:chat-voice-finish")?;
        app.call_fake("nsh-extra/speech", "hear", &["voice text".into()])?;
        app.press("id:chat-voice-finish")?;
        app.wait_for("id:chat-input")?;
        app.wait_for("id:chat-send")?;
        assert_eq!(
            app.screen().input_text("id:chat-input")?,
            Some("Prefix voice text")
        );
        Ok(())
    }

    #[test]
    fn permission_denial_restores_draft_and_shows_localized_notice() -> Result<(), String> {
        let _g = VOICE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut app = start_with_speech_fake();
        app.wait_for("id:chat-input")?;
        app.type_text("id:chat-input", "Keep me")?;
        app.press("id:chat-attach")?;
        app.wait_for("id:chat-voice-sheet")?;
        app.press("id:chat-voice-sheet")?;
        app.wait_for("id:chat-voice-finish")?;
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let seen_cb = seen.clone();
        app.on_dialog(move |req| {
            if let Ok(mut list) = seen_cb.lock() {
                list.push(req.title.clone().unwrap_or_default());
            }
            nsh_testing::DialogAnswer::Press("Enable in settings".to_owned())
        });
        app.call_fake("nsh-extra/speech", "end", &["not-allowed".into()])?;
        app.wait_for("id:chat-voice-open-settings")?;
        assert_eq!(app.screen().input_text("id:chat-input")?, Some("Keep me"));
        let titles = seen.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(
            titles.len(),
            1,
            "expected one permission alert, got {titles:?}"
        );
        assert!(
            titles[0].contains("denied") || titles[0].contains("权限被拒绝"),
            "unexpected alert title: {}",
            titles[0]
        );
        Ok(())
    }

    #[test]
    fn long_dictation_expands_editable_input_and_keeps_manual_edits() -> Result<(), String> {
        let _g = VOICE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut app = start_with_speech_fake();
        app.wait_for("id:chat-input")?;
        app.press("id:chat-voice-start")?;
        app.wait_for("id:chat-voice-finish")?;
        assert!(app.screen().matches("id:chat-voice-status")?);
        let long_text = "这是一段比较长的语音输入内容，用来验证输入框会随着文字增多自动换行增高，而不是被限制在两行以内。我们可以继续说下去，直到内容超出最大高度后再滚动查看。";
        app.call_fake("nsh-extra/speech", "hear", &[long_text.into()])?;
        let input_text = app.screen().input_text("id:chat-input")?;
        assert_eq!(input_text, Some(long_text));
        let rect = app.screen().layout("id:chat-input")?.unwrap();
        assert!(
            rect.bounds.size.height.0 > 50.0,
            "input should grow beyond one or two lines: {rect:?}"
        );
        app.press("id:chat-voice-finish")?;
        app.wait_for("id:chat-send")?;
        Ok(())
    }

    #[component]
    fn SpeechSettingsFixture() -> impl IntoElement {
        speech_prefs_test_init();
        let chat = Chat::new(signal(vec![Route::Devices]));
        nav_stack().flex_1().w_full().child(chat.devices_page())
    }

    fn speech_prefs_test_init() {
        crate::speech_prefs::capture_system_locale_early();
        crate::speech_prefs::reset_for_tests();
    }

    #[test]
    fn settings_speech_language_choice_is_used_and_persisted() -> Result<(), String> {
        let _g = VOICE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        speech_prefs_test_init();
        assert_eq!(
            crate::speech_prefs::load(),
            peno_chat_presentation::speech::SpeechLanguage::System
        );
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<SpeechSettingsFixture>());
        config.ui_sets = vec![nsh_extra::registry()];
        let mut app = Headless::start(config).unwrap();
        app.wait_for("id:voice-lang-row")?;
        app.press("id:voice-lang-row")?;
        app.wait_for("id:voice-lang-option-ja-JP")?;
        app.press("id:voice-lang-option-ja-JP")?;
        app.wait_for_gone(
            "id:voice-lang-option-ja-JP",
            std::time::Duration::from_secs(2),
        )?;
        assert_eq!(crate::speech_prefs::load().as_str(), "ja-JP");
        assert_eq!(
            crate::speech_prefs::effective_tag(crate::speech_prefs::load()),
            "ja-JP"
        );
        assert_eq!(
            crate::speech_prefs::effective_tag(
                peno_chat_presentation::speech::SpeechLanguage::System
            ),
            crate::speech_prefs::system_language_tag()
        );
        Ok(())
    }
}
