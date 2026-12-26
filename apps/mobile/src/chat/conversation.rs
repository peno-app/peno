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
                    .child(view().w(px(36.)).h(px(5.)).rounded_full().bg(MUTED.opacity(0.28))),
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
                    )),
            )
    }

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
            .hover(|s| s.bg(match variant {
                DecisionStyle::Primary => BLUE_BUTTON.opacity(0.88),
                DecisionStyle::DangerTint => RED.opacity(0.16),
                DecisionStyle::NeutralWide => MUTED.opacity(0.16),
            }))
            .active(|s| s.opacity(0.78))
            .focus_visible(|s| s.outline(px(2.)).outline_color(if matches!(variant, DecisionStyle::DangerTint) { RED } else { BLUE }))
            .on_press(move || self.respond(decision))
            .child(
                text(label)
                    .text_size(if matches!(variant, DecisionStyle::NeutralWide) { px(13.) } else { px(14.5) })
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
                        .gap(px(3.))
                        .child(
                            text(|| tr("Queued for next turn", "排队等待发送"))
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(BLUE),
                        )
                        .child(
                            text(move || self.queued.with(|queue| queue.join("\n")))
                                .selectable(true)
                                .text_size(px(14.))
                                .line_height(px(20.))
                                .text_color(INK),
                        ),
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
                            .child(picker.panel())
                            .child(
                                view()
                                    .flex_row()
                                    .items_end()
                                    .gap(px(2.))
                                    .bg(PANEL)
                                    .border_1()
                                    .border_color(MUTED.opacity(0.18))
                                    .rounded(px(26.))
                                    .px(px(6.))
                                    .py(px(6.))
                                    .child(when(has_controls, move || {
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
                                        move || self.capabilities.with(|c| c.attachments),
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
                                                if running() && self.capabilities.with(|c| c.queue)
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
                                            .on_change(move |s: &str| picker.changed(s))
                                            .on_selection_change(move |s: &Selection| {
                                                picker
                                                    .caret
                                                    .set((s.start == s.end).then_some(s.end));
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
                                                let height = (size.height.min(px(108.)) + px(20.))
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
                                        move || stoppable() && (draft_empty() || waiting()),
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
                                    .child(when(
                                        move || !(stoppable() && (draft_empty() || waiting())),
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
                                                    Some(SharedString::from(tr("Send", "发送")))
                                                })
                                                .on_press(move || self.send())
                                                .child(icon(ICON_ARROW_UP, 20.0, move || {
                                                    if send_enabled() { BUTTON_TEXT } else { MUTED }
                                                }))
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
