use super::*;

#[derive(Clone, Copy)]
enum DecisionStyle {
    Primary,
    DangerTint,
    NeutralWide,
}

impl Chat {
    pub(super) fn attachment_sheet(self) -> impl IntoElement {
        view()
            .w_full()
            .pl_safe_area_plus(px(16.))
            .pr_safe_area_plus(px(16.))
            .rounded_t(px(28.))
            .pt(px(10.))
            .pb_safe_area_plus(px(16.))
            .gap(px(14.))
            .bg(PAPER)
            .child(
                view()
                    .w_full()
                    .items_center()
                    .pb(px(4.))
                    .accessibility_elements_hidden(true)
                    .child(
                        view()
                            .w(px(36.))
                            .h(px(5.))
                            .rounded_full()
                            .bg(MUTED.opacity(0.28)),
                    ),
            )
            .child(
                text(|| tr("Add to message", "添加到消息"))
                    .text_size(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(INK),
            )
            .child(
                view()
                    .w_full()
                    .rounded(px(18.))
                    .border_1()
                    .border_color(MUTED.opacity(0.12))
                    .bg(PANEL)
                    .p(px(4.))
                    .child(self.attachment_action(
                        "chat-pick-photos",
                        || tr("Choose photos", "选择照片"),
                        || tr("Choose from your library", "从照片图库中选择"),
                        ICON_IMAGE,
                        true,
                    ))
                    .child(view().mx(px(12.)).h(px(1.)).bg(MUTED.opacity(0.10)))
                    .child(self.attachment_action(
                        "chat-pick-files",
                        || tr("Choose files", "选择文件"),
                        || tr("Browse documents", "浏览文稿和文件"),
                        ICON_FILE,
                        false,
                    ))
                    .child(view().mx(px(12.)).h(px(1.)).bg(MUTED.opacity(0.10)))
                    .child(
                        button()
                            .test_id("chat-voice-sheet")
                            .w_full()
                            .min_h(px(68.))
                            .px(px(12.))
                            .rounded(px(14.))
                            .flex_row()
                            .items_center()
                            .gap(px(12.))
                            .transition_colors()
                            .duration(if reduce_motion() { 0.0 } else { 120.0 })
                            .ease_out()
                            .active(|s| s.bg(MUTED.opacity(0.08)))
                            .focus_visible(|s| s.bg(BLUE.opacity(0.08)))
                            .accessibility_label(move || {
                                Some(SharedString::from(tr("Voice input", "语音输入")))
                            })
                            .on_press(move || {
                                self.attach_sheet_open.set(false);
                                self.start_voice();
                            })
                            .child(
                                view()
                                    .w(px(42.))
                                    .h(px(42.))
                                    .rounded(px(13.))
                                    .bg(BLUE.opacity(0.09))
                                    .items_center()
                                    .justify_center()
                                    .child(icon(voice::ICON_MIC, 21.0, BLUE)),
                            )
                            .child(
                                view()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .gap(px(3.))
                                    .child(
                                        text(|| tr("Voice input", "语音输入"))
                                            .text_size(px(16.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(INK),
                                    )
                                    .child(
                                        text(|| {
                                            tr(
                                                "Dictate a message into the input field",
                                                "用说话的方式把内容写进输入框",
                                            )
                                        })
                                        .text_size(px(13.))
                                        .text_color(MUTED),
                                    ),
                            ),
                    ),
            )
    }
}

impl Chat {
    fn attachment_action(
        self,
        id: &'static str,
        title: impl Fn() -> &'static str + 'static,
        description: impl Fn() -> &'static str + 'static,
        glyph: &'static str,
        photos: bool,
    ) -> impl IntoElement {
        button()
            .test_id(id)
            .w_full()
            .min_h(px(68.))
            .px(px(12.))
            .rounded(px(14.))
            .flex_row()
            .items_center()
            .gap(px(12.))
            .transition_colors()
            .duration(if reduce_motion() { 0.0 } else { 120.0 })
            .ease_out()
            .active(|s| s.bg(MUTED.opacity(0.08)))
            .disabled(move || self.pending.get())
            .disabled_style(|s| s.opacity(0.45))
            .focus_visible(|s| s.bg(BLUE.opacity(0.08)))
            .on_press(move || self.choose(photos))
            .child(
                view()
                    .w(px(42.))
                    .h(px(42.))
                    .rounded(px(13.))
                    .bg(BLUE.opacity(0.09))
                    .items_center()
                    .justify_center()
                    .child(icon(glyph, 21.0, BLUE)),
            )
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(3.))
                    .child(
                        text(title)
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(INK),
                    )
                    .child(text(description).text_size(px(12.)).text_color(MUTED)),
            )
            .child(icon(ICON_CHEVRON_RIGHT, 16.0, MUTED))
    }

    pub(super) fn attachment_strip(self) -> impl IntoElement {
        when(
            move || !self.attachments.with(Vec::is_empty),
            move || {
                scroll()
                    .horizontal()
                    .w_full()
                    .h_16()
                    .child(view().flex_row().gap_2().child(each(
                        move || self.attachments.get(),
                        |file: &DraftAttachment| file.meta.id,
                        move |row, _| {
                            let file = row.get_untracked();
                            let id = file.meta.id;
                            let remove_label = crate::i18n::remove_file(&file.meta.name);
                            let preview = self.previews.card(AttachmentView::from(&file), true);
                            view()
                                .w_52()
                                .flex_row()
                                .items_center()
                                .gap(px(8.))
                                .px(px(8.))
                                .py(px(6.))
                                .rounded(px(12.))
                                .bg(PANEL)
                                .child(preview)
                                .child(
                                    button()
                                        .test_id(&format!("chat-attachment-remove-{id}"))
                                        .w_12()
                                        .h_12()
                                        .rounded_full()
                                        .items_center()
                                        .justify_center()
                                        .disabled(move || self.pending.get())
                                        .disabled_style(|s| s.opacity(0.4))
                                        .active(|s| s.opacity(0.6))
                                        .focus_visible(|s| s.bg(BLUE.opacity(0.15)))
                                        .accessibility_label(move || {
                                            Some(SharedString::from(remove_label.clone()))
                                        })
                                        .on_press(move || self.remove_attachment(id))
                                        .child(icon(ICON_CLOSE, 16.0, MUTED)),
                                )
                        },
                    )))
            },
        )
    }

    fn decision_button(
        self,
        id: &'static str,
        label: impl Fn() -> &'static str + 'static,
        decision: Decision,
        variant: DecisionStyle,
    ) -> impl IntoElement {
        let h = match variant {
            DecisionStyle::NeutralWide => px(40.),
            _ => px(46.),
        };
        button()
            .test_id(id)
            .w_full()
            .flex_1()
            .min_w(px(0.))
            .h(h)
            .rounded(px(13.))
            .items_center()
            .justify_center()
            .transition_colors()
            .duration(120.)
            .ease_out()
            .disabled(move || self.pending.get())
            .disabled_style(|s| s.opacity(0.5))
            .bg(match variant {
                DecisionStyle::Primary => BLUE_BUTTON,
                DecisionStyle::DangerTint => RED.opacity(0.10),
                DecisionStyle::NeutralWide => MUTED.opacity(0.10),
            })
            .hover(|s| {
                s.bg(match variant {
                    DecisionStyle::Primary => BLUE_BUTTON.opacity(0.88),
                    DecisionStyle::DangerTint => RED.opacity(0.16),
                    DecisionStyle::NeutralWide => MUTED.opacity(0.16),
                })
            })
            .active(|s| s.opacity(0.78))
            .focus_visible(|s| {
                s.outline(px(2.))
                    .outline_color(if matches!(variant, DecisionStyle::DangerTint) {
                        RED
                    } else {
                        BLUE
                    })
            })
            .on_press(move || self.respond(decision))
            .child(
                text(label)
                    .text_size(if matches!(variant, DecisionStyle::NeutralWide) {
                        px(13.)
                    } else {
                        px(14.5)
                    })
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(match variant {
                        DecisionStyle::Primary => BUTTON_TEXT,
                        DecisionStyle::DangerTint => RED,
                        DecisionStyle::NeutralWide => INK,
                    }),
            )
    }

    fn approval_panel(self) -> impl IntoElement {
        view().w_full().px(px(12.)).pt(px(6.)).child(when(
            move || self.interaction.with(Option::is_some),
            move || {
                view()
                    .test_id("chat-approval-panel")
                    .w_full()
                    .rounded(px(20.))
                    .bg(PANEL)
                    .border(px(1.5))
                    .border_color(RED.opacity(0.28))
                    .p(px(14.))
                    .gap(px(10.))
                    .child(
                        view()
                            .w_full()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(5.))
                                    .px(px(8.))
                                    .py(px(4.))
                                    .rounded(px(7.))
                                    .bg(RED.opacity(0.10))
                                    .child(icon(crate::ui::ICON_WARNING, 12., RED))
                                    .child(
                                        text(|| tr("Approval required", "需要审批"))
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(RED),
                                    ),
                            )
                            .child(
                                text(|| tr("From your desktop", "来自桌面端"))
                                    .text_xs()
                                    .text_color(MUTED),
                            ),
                    )
                    .child(
                        view()
                            .gap(px(5.))
                            .child(
                                text(move || match self.interaction.get() {
                                    Some(Interaction::Approval { tool, .. }) => tool,
                                    None => String::new(),
                                })
                                .font_family("monospace")
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(14.))
                                .text_color(INK),
                            )
                            .child(
                                view()
                                    .w_full()
                                    .rounded(px(11.))
                                    .bg(PAPER)
                                    .px(px(11.))
                                    .py(px(9.))
                                    .child(
                                        text(move || match self.interaction.get() {
                                            Some(Interaction::Approval { summary, .. }) => summary,
                                            None => String::new(),
                                        })
                                        .selectable(true)
                                        .text_size(px(13.))
                                        .line_height(px(19.))
                                        .text_color(INK),
                                    ),
                            ),
                    )
                    .child(
                        view()
                            .w_full()
                            .flex_row()
                            .gap(px(8.))
                            .child(self.decision_button(
                                "chat-deny",
                                || tr("Deny", "拒绝"),
                                Decision::Deny,
                                DecisionStyle::DangerTint,
                            ))
                            .child(self.decision_button(
                                "chat-allow-once",
                                || tr("Allow once", "允许一次"),
                                Decision::AllowOnce,
                                DecisionStyle::Primary,
                            )),
                    )
                    .child(when(
                        move || self.capabilities.with(|c| c.allow_always),
                        move || {
                            view().w_full().child(self.decision_button(
                                "chat-allow-always",
                                || tr("Always allow", "本次会话始终允许"),
                                Decision::AllowAlways,
                                DecisionStyle::NeutralWide,
                            ))
                        },
                    ))
            },
        ))
    }

    fn queued_panel(self) -> impl IntoElement {
        let indexed = computed(move || {
            self.queued
                .with(|queue| queue.iter().cloned().enumerate().collect::<Vec<_>>())
        });
        when(
            move || !self.queued.get().is_empty(),
            move || {
                view().w_full().px(px(12.)).pt(px(6.)).child(
                    view()
                        .w_full()
                        .rounded(px(20.))
                        .bg(PANEL)
                        .border_1()
                        .border_color(BLUE.opacity(0.16))
                        .px(px(14.))
                        .py(px(10.))
                        .gap(px(6.))
                        .child(
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap(px(6.))
                                .child(
                                    text(|| tr("Queued for next turn", "排队等待发送"))
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(BLUE),
                                )
                                .child(
                                    text(move || format!("· {}", self.queued.with(Vec::len)))
                                        .text_size(px(12.))
                                        .text_color(MUTED),
                                ),
                        )
                        .child(
                            text(|| tr("Won't interrupt the current reply", "不会打断当前回复"))
                                .text_size(px(11.5))
                                .text_color(MUTED),
                        )
                        .child(view().w_full().flex_col().gap(px(6.)).child(each(
                            indexed,
                            |entry: &(usize, String)| entry.0,
                            move |entry, _| {
                                dynamic(move || {
                                    let (_, body) = entry.get();
                                    view()
                                        .w_full()
                                        .flex_row()
                                        .gap(px(8.))
                                        .child(
                                            view()
                                                .w(px(4.))
                                                .h(px(4.))
                                                .rounded_full()
                                                .bg(BLUE.opacity(0.55))
                                                .mt(px(8.)),
                                        )
                                        .child(
                                            view().flex_1().child(
                                                text(move || body.clone())
                                                    .selectable(true)
                                                    .text_size(px(14.))
                                                    .line_height(px(20.))
                                                    .text_color(INK),
                                            ),
                                        )
                                })
                            },
                        ))),
                )
            },
        )
    }

    pub(super) fn conversation(self) -> impl IntoElement {
        let writable = move || {
            self.current
                .with(|s| s.as_ref().is_some_and(|s| s.writable))
        };
        let available = move || {
            if self.pending.get() {
                return false;
            }
            let state = self
                .current
                .with(|s| s.as_ref().map(|s| (s.writable, s.status)));
            match state {
                Some((true, Status::Idle)) => true,
                Some((true, Status::Running | Status::Approval)) => {
                    self.capabilities.with(|c| c.queue)
                }
                _ => false,
            }
        };
        let running = move || {
            self.current.with(|s| {
                s.as_ref()
                    .is_some_and(|s| matches!(s.status, Status::Running | Status::Approval))
            })
        };
        let stoppable = move || self.capabilities.with(|c| c.stop) && running();
        let queue_mode = move || running() && self.capabilities.with(|c| c.queue);
        let draft_empty = move || {
            self.draft.with(|s| s.trim().is_empty()) && self.attachments.with(Vec::is_empty)
        };
        let waiting = move || !self.attachments.with(Vec::is_empty) && running();
        let show_turn_waiting = move || {
            self.sending.get()
                || (self
                    .current
                    .with(|s| s.as_ref().is_some_and(|s| s.status == Status::Running))
                    && !self.messages.with(|messages| {
                        messages.iter().any(|message| match message {
                            Message::Assistant { streaming, .. }
                            | Message::Thinking { streaming, .. } => *streaming,
                            Message::Tool { status, .. } => *status == ToolStatus::Running,
                            Message::User { .. } | Message::Notice { .. } => false,
                        })
                    }))
        };
        let send_enabled = move || {
            available()
                && !draft_empty()
                && !waiting()
                && !self.picking.get()
                && self.phase.get() == Phase::Online
        };
        let loading = move || {
            self.current.with(|s| {
                s.as_ref()
                    .is_some_and(|s| s.status == Status::Loading || s.title.is_empty())
            }) && self.messages.with(Vec::is_empty)
        };
        let has_controls = move || {
            self.capabilities.with(|c| c.controls)
                && self.controls.with(|c| {
                    !c.models.is_empty()
                        || c.allow_default_effort
                        || !c.effort_options.is_empty()
                        || !c.permission_modes.is_empty()
                })
        };
        let session = self;
        view()
            .w_full()
            .flex_1()
            .bg(PAPER)
            .child(when(
                move || self.truncated.get(),
                move || {
                    view().w_full().items_center().pt(px(6.)).child(
                        text(|| tr("Some message text was clipped.", "部分消息内容已截断。"))
                            .text_size(px(12.))
                            .text_color(MUTED),
                    )
                },
            ))
            .child(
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
                .header(when(
                    move || self.loading_older.get() && self.pending.get(),
                    move || {
                        view().w_full().items_center().py(px(10.)).child(
                            crate::ui::loading::loading_status("chat-history-loading", || {
                                tr("Loading earlier messages…", "正在加载更早消息…").to_owned()
                            }),
                        )
                    },
                ))
                .footer(when(show_turn_waiting, move || {
                    view()
                        .test_id("chat-turn-waiting")
                        .w_full()
                        .px(px(16.))
                        .py(px(10.))
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            view()
                                .w(px(14.))
                                .h(px(14.))
                                .rounded_full()
                                .border(px(1.5))
                                .border_color(BLUE.opacity(0.28))
                                .border_t_color(BLUE)
                                .when(!reduce_motion(), |v| {
                                    v.animation(
                                        KeyframeAnimation::new(Keyframes::Spin).frame_rate(30.0),
                                    )
                                }),
                        )
                        .child(
                            text(move || {
                                if self.sending.get() {
                                    tr("Sending…", "正在发送…")
                                } else {
                                    tr("Working…", "处理中…")
                                }
                            })
                            .text_size(px(13.))
                            .text_color(MUTED),
                        )
                }))
                .on_load_more_at_start(move || self.load_older())
                .estimated_item_size(px(84.))
                .test_id("chat-timeline")
                .element_ref(&self.timeline)
                .initial_scroll_at_end()
                .follow_end(px(96.))
                .follow_end_animated(self.follow_animated)
                .on_content_size_change(move |_: &Size<Points>| {
                    if !self.follow_animated.get_untracked()
                        && !self.messages.with_untracked(Vec::is_empty)
                    {
                        self.follow_animated.set(true);
                    }
                })
                .flex_1()
                .w_full()
                .empty(
                    when(loading, || {
                        view().w_full().px(px(24.)).py(px(56.)).child(
                            crate::ui::loading::conversation_loading(
                                "chat-conversation-loading",
                                || tr("Loading conversation…", "正在加载会话…"),
                            ),
                        )
                    })
                    .otherwise(move || {
                        view()
                            .w_full()
                            .items_center()
                            .px(px(28.))
                            .py(px(88.))
                            .gap(px(8.))
                            .child(
                                text(move || {
                                    if writable() {
                                        tr("What can I help with?", "有什么可以帮你？")
                                    } else {
                                        i18n::no_messages()
                                    }
                                })
                                .font_weight(FontWeight::BOLD)
                                .text_size(px(24.))
                                .text_color(INK)
                                .text_center(),
                            )
                            .child(when(writable, || {
                                text(|| {
                                    tr(
                                        "Send a message to start this session.",
                                        "发送消息，开始这次会话。",
                                    )
                                })
                                .text_size(px(14.))
                                .text_color(MUTED)
                                .text_center()
                            }))
                    }),
                ),
            )
            .child(self.previews.overlay())
            .child(self.queued_panel())
            .child(self.approval_panel())
            .child(
                view()
                    .w_full()
                    .px(px(12.))
                    .pt(px(6.))
                    .gap(px(4.))
                    .child(when(
                        move || !self.error.get().is_empty(),
                        move || view().px(px(8.)).child(self.error_view()),
                    ))
                    .child(when(
                        move || !writable() && !loading() && self.error.get().is_empty(),
                        move || {
                            view().w_full().items_center().py(px(8.)).child(
                                text(|| request_error(Problem::ReadOnly))
                                    .text_size(px(13.))
                                    .text_color(MUTED)
                                    .text_center(),
                            )
                        },
                    ))
                    .child(when(writable, move || {
                        let picker = skills::Picker::new(self);
                        self.voice_input_ref.replace(Some(picker.input));
                        self.voice.input_ref.replace(Some(picker.input));
                        let notice = computed(move || {
                            self.controls.with(|c| {
                                i18n::permission_notice(
                                    &c.permission_mode,
                                    !c.permission_modes.is_empty(),
                                )
                            })
                        });
                        view()
                            .gap(px(6.))
                            .child(when(
                                move || notice.get().is_some(),
                                move || {
                                    text(move || notice.get().unwrap_or_default())
                                        .test_id("chat-permission-notice")
                                        .accessibility_live_region(|| nsh_core::LiveRegion::Polite)
                                        .text_xs()
                                        .text_color(AMBER)
                                        .text_center()
                                },
                            ))
                            .child(self.attachment_strip())
                            .child(when(
                                move || {
                                    self.upload.get().is_some()
                                        || waiting()
                                        || self.picking.get()
                                        || self.phase.get() != Phase::Online
                                },
                                move || {
                                    text(move || match self.upload.get() {
                                        Some(percent) => crate::i18n::upload_status(percent),
                                        None if self.phase.get() != Phase::Online => {
                                            tr("Reconnecting…", "正在重连…").into()
                                        }
                                        None if self.picking.get() => {
                                            tr("Preparing files…", "正在准备附件…").into()
                                        }
                                        None => tr(
                                            "Send attachments when the reply finishes.",
                                            "回复结束后即可发送附件。",
                                        )
                                        .into(),
                                    })
                                    .text_sm()
                                    .text_color(MUTED)
                                },
                            ))
                            .child(when(
                                move || self.voice.notice.get().is_some(),
                                move || {
                                    view()
                                        .test_id("chat-voice-notice")
                                        .accessibility_live_region(|| nsh_core::LiveRegion::Polite)
                                        .w_full()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(8.))
                                        .rounded(px(12.))
                                        .bg(if self.voice.permission_denied.get() { BLUE.opacity(0.09) } else { MUTED.opacity(0.07) })
                                        .px(px(12.))
                                        .py(px(8.))
                                        .child(
                                            text(move || self.voice.notice.get().unwrap_or_default())
                                                .flex_1()
                                                .min_w(px(0.))
                                                .text_xs()
                                                .line_height(px(17.))
                                                .text_color(INK),
                                        )
                                        .child(when(
                                            move || self.voice.permission_denied.get(),
                                            move || {
                                                button()
                                                    .test_id("chat-voice-open-settings")
                                                    .w(px(76.))
                                                    .h(px(44.))
                                                    .px(px(12.))
                                                    .rounded(px(10.))
                                                    .items_center()
                                                    .justify_center()
                                                    .bg(BLUE_BUTTON)
                                                    .active(|s| s.opacity(0.8))
                                                    .accessibility_label(move || {
                                                        Some(SharedString::from(tr("Open system settings", "打开系统设置")))
                                                    })
                                                    .on_press(move || open_voice_app_settings(self))
                                                    .child(
                                                        text(|| tr("Open settings", "去设置"))
                                                            .text_xs()
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(BUTTON_TEXT),
                                                    )
                                            },
                                        ))
                                },
                            ))
                            .child(when(
                                move || self.voice.active.get(),
                                move || {
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(6.))
                                        .px(px(8.))
                                        .test_id("chat-voice-status")
                                        .child(voice_waveform())
                                        .child(
                                            text(|| {
                                                tr(
                                                    "Listening… edit text freely or tap ✓ to finish",
                                                    "正在聆听，可直接修改文字或点 ✓ 完成",
                                                )
                                            })
                                            .flex_1()
                                            .min_w(px(0.))
                                            .number_of_lines(1u32)
                                            .text_size(px(11.))
                                            .text_color(MUTED),
                                        )
                                },
                            ))
                            .child(picker.panel())
                            .child(
                                view()
                                    .flex_row()
                                    .items_end()
                                    .gap(px(2.))
                                    .bg(PANEL)
                                    .border_1()
                                    .transition_colors()
                                    .duration(if reduce_motion() { 0. } else { 180. })
                                    .ease_out()
                                    .border_color(move || {
                                        if self.voice.active.get() {
                                            BRAND_ORANGE.opacity(0.55)
                                        } else {
                                            MUTED.opacity(0.18)
                                        }
                                    })
                                    .rounded(px(26.))
                                    .px(px(6.))
                                    .py(px(6.))
                                    .child(when(
                                        move || !self.voice.active.get() && has_controls(),
                                        move || {
                                        button()
                                            .test_id("chat-controls")
                                            .w(px(44.))
                                            .h(px(44.))
                                            .rounded_full()
                                            .items_center()
                                            .justify_center()
                                            .bg(MUTED.opacity(0.10))
                                            .active(|s| s.opacity(0.65))
                                            .accessibility_label(move || {
                                                Some(SharedString::from(tr(
                                                    "Session controls",
                                                    "会话控制",
                                                )))
                                            })
                                            .on_press(move || {
                                                dismiss_keyboard();
                                                self.sheet_open.set(true);
                                            })
                                            .child(icon(ICON_SLIDERS, 20.0, MUTED))
                                    }))
                                    .child(when(
                                        move || {
                                            !self.voice.active.get()
                                                && self.capabilities.with(|c| c.attachments)
                                        },
                                        move || {
                                            button()
                                                .test_id("chat-attach")
                                                .w(px(44.))
                                                .h(px(44.))
                                                .rounded_full()
                                                .items_center()
                                                .justify_center()
                                                .disabled(move || {
                                                    self.pending.get()
                                                        || self.picking.get()
                                                        || self.attachments.with(Vec::len)
                                                            >= MAX_ATTACHMENTS
                                                })
                                                .bg(MUTED.opacity(0.10))
                                                .active(|s| s.opacity(0.65))
                                                .accessibility_label(move || {
                                                    Some(SharedString::from(tr(
                                                        "Attach files and images",
                                                        "添加文件和图片",
                                                    )))
                                                })
                                                .disabled_style(|s| s.opacity(0.4))
                                                .focus_visible(|s| s.bg(BLUE.opacity(0.15)))
                                                .on_press(move || {
                                                    dismiss_keyboard();
                                                    self.attach_sheet_open.set(true);
                                                })
                                                .child(icon(ICON_PLUS, 18.0, MUTED))
                                        },
                                    ))
                                    .child(
                                        input()
                                        .test_id("chat-input")
                                        .label(move || tr("Message", "消息"))
                                        .placeholder(move || {
                                            if self.voice.active.get() {
                                                tr("Speak now…", "请说话…")
                                            } else if running()
                                                && self.capabilities.with(|c| c.queue)
                                            {
                                                tr(
                                                    "Queue next message…",
                                                    "输入下一条消息，当前回复结束后发送…",
                                                )
                                            } else {
                                                tr("Message the agent…", "给智能体发消息…")
                                            }
                                        })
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
                                            picker
                                                .caret
                                                .set((s.start == s.end).then_some(s.end));
                                            self.draft_caret.replace(
                                                (s.start == s.end).then_some(s.end),
                                            );
                                        })
                                        .on_key_press(move |key: &str| {
                                            if key == "Escape" && self.voice.active.get() {
                                                self.cancel_voice();
                                            }
                                        })
                                        .on_composition_change(move |e: &Composition| {
                                            picker.composing.set(e.composing);
                                        })
                                        .submit_behavior(move || {
                                            if picker.has_matches() {
                                                SubmitBehavior::Submit
                                            } else {
                                                SubmitBehavior::Newline
                                            }
                                        })
                                        .on_submit(move |_: &str| picker.accept())
                                        .on_content_size_change(move |size: &Size<Points>| {
                                            let height = (size.height.min(px(140.)) + px(20.))
                                                .max(px(44.));
                                            self.composer_height.set(height);
                                        })
                                        .multiline(true)
                                        .flex_1()
                                        .min_w(px(0.))
                                        .h(move || self.composer_height.get())
                                        .px(px(4.))
                                        .py(px(10.))
                                        .text_color(INK)
                                        .text_size(px(16.))
                                        .line_height(px(22.)),
                                    )
                                    .child(when(
                                        move || self.voice.active.get(),
                                        move || {
                                            button()
                                                .test_id("chat-voice-cancel")
                                                .w(px(44.))
                                                .h(px(44.))
                                                .rounded_full()
                                                .items_center()
                                                .justify_center()
                                                .bg(MUTED.opacity(0.10))
                                                .active(|s| s.opacity(0.65))
                                                .accessibility_label(move || {
                                                    Some(SharedString::from(tr(
                                                        "Cancel voice input",
                                                        "取消语音输入",
                                                    )))
                                                })
                                                .on_press(move || self.cancel_voice())
                                                .child(icon(ICON_CLOSE, 20.0, MUTED))
                                        },
                                    ))
                                    .child(when(
                                        move || self.voice.active.get(),
                                        move || {
                                            button()
                                                .test_id("chat-voice-finish")
                                                .w(px(44.))
                                                .h(px(44.))
                                                .rounded_full()
                                                .relative()
                                                .items_center()
                                                .justify_center()
                                                .bg(move || {
                                                    if self.voice.listening.get() {
                                                        BRAND_ORANGE
                                                    } else {
                                                        BLUE_BUTTON
                                                    }
                                                })
                                                .transition_colors()
                                                .duration(if reduce_motion() { 0. } else { 180. })
                                                .ease_out()
                                                .active(|s| s.scale(if reduce_motion() { 1. } else { 0.95 }))
                                                .accessibility_label(move || {
                                                    Some(SharedString::from(tr(
                                                        "Finish voice input",
                                                        "完成语音输入",
                                                    )))
                                                })
                                                .on_press(move || self.voice.finish())
                                                .child(when(
                                                    move || self.voice.listening.get(),
                                                    voice_halo,
                                                ))
                                                .child(icon(
                                                    voice::ICON_CHECK_DONE,
                                                    20.0,
                                                    move || {
                                                        if self.voice.listening.get() {
                                                            AdaptiveColor::rgb(0xffffff, 0xffffff)
                                                        } else {
                                                            BUTTON_TEXT
                                                        }
                                                    },
                                                ))
                                        },
                                    ))
                                    .child(when(
                                        move || {
                                            !self.voice.active.get()
                                                && stoppable()
                                                && (draft_empty() || waiting())
                                        },
                                        move || {
                                            button()
                                                .test_id("chat-stop")
                                                .w(px(44.))
                                                .h(px(44.))
                                                .rounded_full()
                                                .items_center()
                                                .justify_center()
                                                .bg(INK)
                                                .active(|s| s.opacity(0.72))
                                                .accessibility_label(move || {
                                                    Some(SharedString::from(tr("Stop", "停止")))
                                                })
                                                .on_press(move || self.stop())
                                                .child(icon(ICON_STOP, 18.0, PAPER))
                                        },
                                    ))
                                    // Mic occupies the send slot only when the draft is empty and
                                    // not stoppable; once text exists it becomes Send again so
                                    // the 44pt bar never grows an extra button.
                                    .child(when(
                                        move || {
                                            !self.voice.active.get()
                                                && !(stoppable() && (draft_empty() || waiting()))
                                                && draft_empty()
                                        },
                                        move || {
                                            button()
                                                .test_id("chat-voice-start")
                                                .w(px(44.))
                                                .h(px(44.))
                                                .rounded_full()
                                                .items_center()
                                                .justify_center()
                                                .bg(BRAND_ORANGE.opacity(0.14))
                                                .active(|s| s.opacity(0.65))
                                                .focus_visible(|s| s.bg(BLUE.opacity(0.15)))
                                                .accessibility_label(move || {
                                                    Some(SharedString::from(tr(
                                                        "Voice input",
                                                        "语音输入",
                                                    )))
                                                })
                                                .on_press(move || self.start_voice())
                                                .child(icon(voice::ICON_MIC, 21.0, BLUE))
                                        },
                                    ))
                                    .child(when(
                                        move || {
                                            !self.voice.active.get()
                                                && !(stoppable() && (draft_empty() || waiting()))
                                                && !draft_empty()
                                        },
                                        move || {
                                            button()
                                                .test_id("chat-send")
                                                .w(px(44.))
                                                .h(px(44.))
                                                .rounded_full()
                                                .items_center()
                                                .justify_center()
                                                .disabled(move || !send_enabled())
                                                .bg(move || {
                                                    if send_enabled() {
                                                        BLUE_BUTTON
                                                    } else {
                                                        MUTED.opacity(0.18)
                                                    }
                                                })
                                                .active(|s| s.opacity(0.75))
                                                .accessibility_label(move || {
                                                    Some(SharedString::from(if queue_mode() {
                                                        tr("Queue", "排队")
                                                    } else {
                                                        tr("Send", "发送")
                                                    }))
                                                })
                                                .on_press(move || self.send())
                                                .child(when(
                                                    queue_mode,
                                                    move || {
                                                        icon(ICON_LIST_PLUS, 20.0, move || {
                                                            if send_enabled() {
                                                                BUTTON_TEXT
                                                            } else {
                                                                MUTED
                                                            }
                                                        })
                                                    },
                                                ))
                                                .child(when(
                                                    move || !queue_mode(),
                                                    move || {
                                                        icon(ICON_ARROW_UP, 20.0, move || {
                                                            if send_enabled() {
                                                                BUTTON_TEXT
                                                            } else {
                                                                MUTED
                                                            }
                                                        })
                                                    },
                                                ))
                                        },
                                    )),
                            )
                    })),
            )
            .child(
                sheet()
                    .open(move || Some(session.attach_sheet_open.get()))
                    .on_open_change(move |event: &SheetEvent| {
                        if let SheetEvent::OpenChange(open, _) = event {
                            session.attach_sheet_open.set(*open);
                        }
                    })
                    .on_close(move || session.open_pending_picker())
                    .close_on_swipe(true)
                    .accessibility_label(tr("Add an attachment", "添加附件"))
                    .backdrop_style(|s| s.bg(INK.opacity(0.32)))
                    .child(session.attachment_sheet()),
            )
            .child(
                sheet()
                    .open(move || Some(session.sheet_open.get()))
                    .on_open_change(move |event: &SheetEvent| {
                        if let SheetEvent::OpenChange(open, _) = event {
                            session.sheet_open.set(*open);
                        }
                    })
                    .close_on_swipe(true)
                    .accessibility_label(tr("Session controls", "会话控制"))
                    .backdrop_style(|s| s.bg(INK.opacity(0.32)))
                    .child(session.session_sheet()),
            )
    }
}

fn open_voice_app_settings(chat: Chat) {
    chat.voice.notice.set(None);
    chat.voice.permission_denied.set(false);
    chat.owner.run(|| {
        spawn(async move {
            let _ = nsh_core::mobile::open_app_settings().await;
        });
    });
}

fn voice_bar_motion(index: usize) -> MotionSpec {
    MotionSpec::new(
        KeyframeTiming::new(920.0)
            .easing(Easing::EaseInOut)
            .delay(index as f32 * 115.0)
            .infinite(),
    )
    .values(MotionChannel::ScaleY, [0.38, 1.0, 0.62, 0.38])
}

fn voice_waveform() -> impl IntoElement {
    let heights = [5.0, 12.0, 16.0, 10.0, 4.0];
    view()
        .h(px(18.))
        .flex_none()
        .flex_row()
        .items_center()
        .gap(px(2.5))
        .accessibility_elements_hidden(true)
        .child(wave_bar(0, heights[0]))
        .child(wave_bar(1, heights[1]))
        .child(wave_bar(2, heights[2]))
        .child(wave_bar(3, heights[3]))
        .child(wave_bar(4, heights[4]))
}

fn wave_bar(index: usize, height: f32) -> AnyElement {
    let bar = motion();
    if !reduce_motion() {
        bar.play(voice_bar_motion(index));
    }
    view()
        .w(px(3.))
        .h(px(height))
        .rounded_full()
        .bg(BRAND_ORANGE)
        .origin_center()
        .bind_motion(&bar)
        .into_element()
}

fn voice_halo() -> AnyElement {
    let halo = motion();
    if !reduce_motion() {
        halo.play(
            MotionSpec::new(
                KeyframeTiming::new(1800.0)
                    .easing(Easing::EaseOut)
                    .infinite(),
            )
            .values(MotionChannel::Scale, [1.0, 1.45])
            .values(MotionChannel::Opacity, [0.28, 0.0]),
        );
    }
    view()
        .absolute()
        .inset_0()
        .rounded_full()
        .bg(BRAND_ORANGE)
        .accessibility_elements_hidden(true)
        .bind_motion(&halo)
        .into_element()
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
        config.viewport = Size {
            width: px(390.0),
            height: px(844.0),
        };
        config.ui_sets = vec![nsh_extra::registry()];
        let mut app = Headless::start(config).unwrap();
        app.set_viewport(Size {
            width: px(390.0),
            height: px(844.0),
        })
        .ok();
        app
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
        assert!(!app.shows("id:chat-send"));

        // Mic -> recording bar replaces input, cancel restores draft.
        app.press("id:chat-voice-start")?;
        app.wait_for("id:chat-voice-cancel")?;
        app.wait_for("id:chat-voice-finish")?;
        // Input stays mounted and editable; only Cancel/Done appear on the right.
        assert!(
            app.screen().matches("id:chat-input")?,
            "input layout: {:?}",
            app.screen().layout("id:chat-input")?
        );
        assert!(!app.shows("id:chat-voice-start"));
        assert!(!app.shows("id:chat-attach"));

        // On a compact 320 pt screen the recording bar and all 44 pt targets
        // stay inside the screen width without horizontal overflow.
        app.set_viewport(Size {
            width: px(320.0),
            height: px(640.0),
        })?;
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
                rect.bounds.origin.x.0 + rect.bounds.size.width.0 <= 320.5,
                "{selector} overflows 320 pt screen: {rect:?}"
            );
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
        assert!(!app.shows("id:chat-voice-start"));

        // Non-empty drafts reach voice input through the attachment sheet.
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
        {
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
        }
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
        let chat = Chat::new(signal(vec![Route::Home]));
        chat.voice_lang.set(crate::speech_prefs::load());
        view().flex_1().child(chat.speech_language_menu())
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
