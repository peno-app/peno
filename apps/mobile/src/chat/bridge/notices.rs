//! The TSX conversation notices bridge: Rust owns approvals, the queue,
//! permissions, attachment drafts, error/read-only banners and voice notices;
//! TSX renders the scrollable notice stack and calls Rust commands.

use super::timeline::AttachmentCardView;
use super::*;

#[derive(Clone, PartialEq, JsObject)]
pub struct ApprovalView {
    /// Approval header title.
    pub title: String,
    /// Monospace command summary.
    pub summary: String,
    /// The desktop supports allow-for-session.
    pub allow_always: bool,
    /// Deny button label.
    pub deny_label: String,
    /// Allow once button label.
    pub allow_once_label: String,
    /// Allow for session button label.
    pub allow_always_label: String,
    /// Actions are temporarily disabled.
    pub disabled: bool,
}

#[derive(Clone, PartialEq, JsObject)]
pub struct QueuedItemView {
    /// Stable row key.
    pub key: String,
    /// Prompt id used by commands.
    pub id: u64,
    /// Prompt text.
    pub text: String,
    /// Number of attachments, displayed under the text.
    pub attachment_count: u32,
    /// Localized attachment count label.
    pub attachments_label: String,
    /// The prompt can be withdrawn into the draft.
    pub editable: bool,
    /// A steering prompt is already awaiting confirmation.
    pub steering: bool,
    /// Localized steering label.
    pub steering_label: String,
    /// Send/promote action is visible.
    pub can_send: bool,
    /// Localized send-now / steer-now label.
    pub send_label: String,
    /// Localized send-now / steer-now accessibility label.
    pub send_accessibility: String,
    /// Send action is disabled while the queue is paused.
    pub send_disabled: bool,
    /// Localized edit/withdraw label.
    pub edit_label: String,
    /// Localized edit/withdraw accessibility label.
    pub edit_accessibility: String,
    /// Localized remove label.
    pub remove_label: String,
    /// Localized remove accessibility label.
    pub remove_accessibility: String,
}

#[derive(Clone, PartialEq, JsObject)]
pub struct QueuedView {
    /// Localized queue title.
    pub title: String,
    /// Localized queue hint.
    pub hint: String,
    /// The queue is paused.
    pub paused: bool,
    /// Localized paused hint.
    pub paused_hint: String,
    /// Localized resume label.
    pub resume_label: String,
    /// Queued prompts in order.
    pub items: Vec<QueuedItemView>,
}

#[derive(Clone, PartialEq, JsObject)]
pub struct AttachmentStripView {
    /// Draft attachment cards.
    pub cards: Vec<AttachmentCardView>,
    /// Upload progress percentage, when uploading.
    pub upload_progress: Option<u32>,
    /// Localized upload accessibility label.
    pub upload_label: String,
}

#[derive(Clone, PartialEq, JsObject)]
pub struct NoticesState {
    /// The conversation is writable.
    pub writable: bool,
    /// Pending approval request.
    pub approval: Option<ApprovalView>,
    /// Queued prompts.
    pub queued: Option<QueuedView>,
    /// Transient error text.
    pub error: String,
    /// Read-only title.
    pub read_only_title: String,
    /// Read-only explanation.
    pub read_only_detail: String,
    /// Permission mode notice.
    pub permission_notice: String,
    /// Permission notice can open the options sheet.
    pub permission_details: bool,
    /// Localized chat options accessibility hint.
    pub permission_hint: String,
    /// Draft attachment strip.
    pub attachments: Option<AttachmentStripView>,
    /// Upload, reconnect, file-prep or waiting status.
    pub file_status: String,
    /// Voice dictation notice.
    pub voice_notice: String,
    /// Voice permission was denied.
    pub voice_denied: bool,
    /// Localized open-system-settings label.
    pub voice_settings_label: String,
}

/// The conversation notices' live state and commands.
#[module]
pub struct Notices;

#[module]
impl Notices {
    /// The live notice stack.
    pub fn state(_cx: &mut ModuleCx) -> Memo<NoticesState> {
        let chat = chat();
        computed(move || notices_state(chat))
    }

    /// Answers a pending approval request (`deny`, `allow_once` or `allow_always`).
    pub fn respond(decision: String, _cx: &mut ModuleCx) {
        let value = match decision.as_str() {
            "deny" => Decision::Deny,
            "allow_always" => Decision::AllowAlways,
            _ => Decision::AllowOnce,
        };
        chat().respond(value);
    }

    /// Resumes a paused queue.
    pub fn resume_queue(_cx: &mut ModuleCx) {
        chat().resume_queue();
    }

    /// Withdraws a queued prompt into the draft.
    pub fn withdraw_queued(id: u64, _cx: &mut ModuleCx) {
        chat().withdraw_queued(id);
    }

    /// Promotes a queued prompt to send or steer now.
    pub fn promote_queued(id: u64, _cx: &mut ModuleCx) {
        chat().promote_queued(id);
    }

    /// Removes a queued prompt.
    pub fn remove_queued(id: u64, _cx: &mut ModuleCx) {
        chat().remove_queued(id);
    }

    /// Opens the permission options page.
    pub fn open_permission_details(_cx: &mut ModuleCx) {
        chat().open_options(OptionsPage::Permission);
    }

    /// Removes a draft attachment by id.
    pub fn remove_attachment(id: u64, _cx: &mut ModuleCx) {
        chat().remove_attachment(id);
    }

    /// Opens a draft attachment in the preview overlay.
    pub fn open_attachment(index: u32, _cx: &mut ModuleCx) {
        let chat = chat();
        let file = chat
            .attachments
            .with(|files| files.get(index as usize).map(AttachmentView::from));
        if let Some(file) = file {
            dismiss_keyboard();
            chat.previews.selected.set(Some(file));
        }
    }

    /// Opens system settings after a voice permission denial.
    pub fn open_voice_settings(_cx: &mut ModuleCx) {
        let chat = chat();
        chat.voice.notice.set(None);
        chat.voice.permission_denied.set(false);
        chat.owner.run(|| {
            spawn(async move {
                let _ = nsh_core::mobile::open_app_settings().await;
            })
        });
    }
}

fn notices_state(chat: Chat) -> NoticesState {
    let approval = chat.interaction.with(|interaction| {
        interaction.as_ref().map(|item| {
            let title = match item {
                Interaction::Approval { tool, .. } => i18n::approval_title(tool),
            };
            let summary = match item {
                Interaction::Approval { summary, .. } => summary.clone(),
            };
            ApprovalView {
                title,
                summary,
                allow_always: chat.capabilities.with(|c| c.allow_always),
                deny_label: tr("Deny", "拒绝").to_owned(),
                allow_once_label: tr("Allow once", "允许一次").to_owned(),
                allow_always_label: tr("Allow for this session", "本次会话始终允许").to_owned(),
                disabled: chat.pending.get() || chat.phase.get() != Phase::Online,
            }
        })
    });
    let manage = chat.capabilities.with(|c| c.queue_actions);
    let queued = if chat.queued.with(Vec::is_empty) {
        None
    } else {
        let (send_label, send_accessibility) = if !chat.running() {
            (
                i18n::queued_send_now().to_owned(),
                i18n::queued_send_now_accessibility().to_owned(),
            )
        } else if chat.steer_interrupts.get() {
            (
                i18n::queued_interrupt_steer().to_owned(),
                i18n::queued_interrupt_steer_accessibility().to_owned(),
            )
        } else {
            (
                i18n::queued_steer_now().to_owned(),
                i18n::queued_steer_accessibility().to_owned(),
            )
        };
        let items = chat.queued.with(|queue| {
            queue
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    let id = if item.id == 0 {
                        u64::MAX - index as u64
                    } else {
                        item.id
                    };
                    let steering = chat.steering_id.get() == Some(item.id);
                    QueuedItemView {
                        key: id.to_string(),
                        id: item.id,
                        text: item.text.clone(),
                        attachment_count: item.attachment_count as u32,
                        attachments_label: if item.attachment_count > 0 {
                            i18n::queued_attachments(item.attachment_count)
                        } else {
                            String::new()
                        },
                        editable: item.attachment_count == 0,
                        steering,
                        steering_label: i18n::queued_steering().to_owned(),
                        can_send: !chat.running() || chat.can_steer.get(),
                        send_label: send_label.clone(),
                        send_accessibility: send_accessibility.clone(),
                        send_disabled: chat.running() && chat.queue_paused.get(),
                        edit_label: i18n::queued_edit().to_owned(),
                        edit_accessibility: i18n::queued_edit_accessibility().to_owned(),
                        remove_label: i18n::queued_remove().to_owned(),
                        remove_accessibility: i18n::queued_remove_accessibility().to_owned(),
                    }
                })
                .collect::<Vec<_>>()
        });
        Some(QueuedView {
            title: i18n::queued_title(chat.queued.with(Vec::len)),
            hint: i18n::queued_hint().to_owned(),
            paused: chat.queue_paused.get() && manage,
            paused_hint: i18n::queued_paused_hint().to_owned(),
            resume_label: i18n::queued_resume().to_owned(),
            items: if manage { items } else { vec![] },
        })
    };
    let attachments = if chat.attachments.with(Vec::is_empty) {
        None
    } else {
        Some(AttachmentStripView {
            cards: chat.attachments.with(|files| {
                files
                    .iter()
                    .map(|file| {
                        let view = AttachmentView::from(file);
                        AttachmentCardView {
                            id: file.meta.id.to_string(),
                            name: view.name.clone(),
                            size: view.size.clone(),
                            image: view.image.as_ref().map(|src| src.to_string()),
                            label: crate::i18n::attachment_action(&view.name, view.image.is_some()),
                            remove_label: crate::i18n::remove_file(&view.name),
                        }
                    })
                    .collect()
            }),
            upload_progress: chat.upload.get().map(|percent| percent as u32),
            upload_label: tr("Sending attachments", "正在发送附件").to_owned(),
        })
    };
    let file_status = match chat.upload.get() {
        Some(percent) => i18n::upload_status(percent),
        None if chat.phase.get() != Phase::Online => tr("Reconnecting…", "正在重连…").into(),
        None if chat.picking.get() => tr("Preparing files…", "正在准备附件…").into(),
        None => tr(
            "Send attachments when the reply finishes.",
            "回复结束后即可发送附件。",
        )
        .into(),
    };
    let show_file_status = chat.upload.get().is_some()
        || chat.waiting_files()
        || chat.picking.get()
        || (chat.phase.get() != Phase::Online && !chat.messages_from_cache.get());
    let read_only =
        !chat.writable() && !chat.loading_conversation() && chat.error.with(String::is_empty);
    NoticesState {
        writable: chat.writable(),
        approval,
        queued,
        error: chat.error.get(),
        read_only_title: if read_only {
            tr("Read only", "只读").to_owned()
        } else {
            String::new()
        },
        read_only_detail: if read_only {
            request_error(Problem::ReadOnly).to_owned()
        } else {
            String::new()
        },
        permission_notice: if chat.writable() {
            chat.controls
                .with(|c| {
                    i18n::permission_notice(&c.permission_mode, !c.permission_modes.is_empty())
                })
                .unwrap_or_default()
                .to_owned()
        } else {
            String::new()
        },
        permission_details: chat.has_controls(),
        permission_hint: tr("Chat options", "聊天选项").to_owned(),
        attachments,
        file_status: if show_file_status {
            file_status.to_owned()
        } else {
            String::new()
        },
        voice_notice: chat.voice.notice.get().unwrap_or_default(),
        voice_denied: chat.voice.permission_denied.get(),
        voice_settings_label: tr("Open system settings", "打开系统设置").to_owned(),
    }
}

pub(crate) fn register(registry: &mut Registry) {
    registry.module::<Notices>();
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::EngineConfig;
    use nsh_testing::Headless;

    #[component]
    fn Fixture() -> impl IntoElement {
        let chat = Chat::new(signal(vec![Route::Home]));
        chat.phase.set(Phase::Online);
        chat.current.set(Some(Session {
            id: 7,
            title: "Demo".into(),
            agent: "Claude".into(),
            agent_id: None,
            last_message: None,
            status: Status::Approval,
            writable: true,
            pinned: false,
            draft: false,
            updated_at_ms: None,
        }));
        chat.capabilities.set(Capabilities {
            queue_actions: true,
            allow_always: true,
            ..Default::default()
        });
        chat.interaction.set(Some(Interaction::Approval {
            request_id: "req-1".into(),
            tool: "Bash".into(),
            summary: "rm -rf tmp".into(),
        }));
        chat.queued.set(vec![QueuedPrompt {
            id: 9,
            text: "Follow up".into(),
            attachment_count: 0,
        }]);
        chat.controls.set(SessionControls {
            permission_mode: "auto".into(),
            ..empty_controls()
        });
        chat.voice.notice.set(Some("Microphone denied".into()));
        chat.voice.permission_denied.set(true);
        view().child(text(move || {
            let state = notices_state(chat);
            format!(
                "{}|{}|{}|{}|{}|{}",
                state.approval.as_ref().map_or("", |a| a.summary.as_str()),
                state
                    .queued
                    .as_ref()
                    .map_or("", |q| q.items.first().map_or("", |i| i.text.as_str())),
                state.permission_notice,
                state.voice_notice,
                state.voice_denied,
                state.read_only_title
            )
        }))
    }

    #[test]
    fn notices_state_publishes_approval_queue_permission_and_voice_dto() {
        let mut app =
            Headless::start(EngineConfig::new(nsh_testing::windowed_root::<Fixture>())).unwrap();
        app.wait_for(
            "rm -rf tmp|Follow up|Auto-review: the agent can approve actions on its own.|Microphone denied|true|",
        )
        .unwrap();
    }
}
