use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use nsh_core::picker::{FilePickRequest, PickRequest, PickedFile, PickedStatus};
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) struct PendingPick {
    pub(super) photos: bool,
    pub(super) session: u64,
    pub(super) remaining: usize,
    pub(super) desktop: Option<String>,
}

#[derive(Clone, PartialEq)]
pub(super) struct DraftAttachment {
    pub meta: probe::app::AttachmentMeta,
    pub data: nsh_core::ImageData,
    pub preview: Option<SharedString>,
}

impl DraftAttachment {
    pub fn size(&self) -> usize {
        self.data.len()
    }

    pub(super) fn prepare(file: PickedFile) -> Option<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        if file.status != PickedStatus::Read
            || !(1..=MAX_ATTACHMENT_BYTES).contains(&file.data.len())
        {
            return None;
        }
        let meta = probe::app::AttachmentMeta {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            name: file.name,
            mime: file.mime,
            size: file.data.len() as u64,
            sha256: Sha256::digest(file.data.bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
        };
        if !meta.valid() {
            return None;
        }
        let preview = matches!(
            meta.mime.as_str(),
            "image/png" | "image/jpeg" | "image/webp" | "image/gif"
        )
        .then(|| {
            SharedString::from(format!(
                "data:{};base64,{}",
                meta.mime,
                STANDARD.encode(file.data.bytes())
            ))
        });
        Some(Self {
            meta,
            data: file.data,
            preview,
        })
    }
}

impl Chat {
    fn keep_files(self, session: u64, files: Vec<DraftAttachment>) {
        self.file_drafts.with(|drafts| {
            if files.is_empty() {
                drafts.remove(&session);
            } else {
                drafts.insert(session, files.clone());
            }
        });
        self.attachments.set(files);
    }

    pub(super) fn remove_attachment(self, id: u64) {
        if self.pending.get_untracked() {
            return;
        }
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        let mut files = self.attachments.get_untracked();
        files.retain(|f| f.meta.id != id);
        self.keep_files(session.id, files);
        self.error.set(String::new());
    }

    pub(super) fn choose(self, photos: bool) {
        let Some(session) = self.current.get_untracked() else {
            self.attach_sheet_open.set(false);
            return;
        };
        let remaining = MAX_ATTACHMENTS.saturating_sub(self.attachments.with_untracked(Vec::len));
        if remaining == 0 || self.pending.get_untracked() || self.picking.get_untracked() {
            self.attach_sheet_open.set(false);
            return;
        }
        self.pending_pick.replace(Some(PendingPick {
            photos,
            session: session.id,
            remaining,
            desktop: self.devices.with_untracked(Devices::draft_key),
        }));
        self.picking.set(true);
        self.attach_sheet_open.set(false);
    }

    pub(super) fn open_pending_picker(self) {
        let Some(pending) = self.pending_pick.replace(None) else {
            return;
        };
        if self.pending.get_untracked()
            || self.devices.with_untracked(Devices::draft_key) != pending.desktop
            || !self.current.with_untracked(|s| {
                s.as_ref()
                    .is_some_and(|s| s.id == pending.session && s.writable)
            })
        {
            self.picking.set(false);
            return;
        }
        self.owner.run(|| {
            spawn(async move {
                // NSH emits SheetEvent::Close after the exit motion. Wait for
                // UIKit to finish removing the modal before presenting system UI.
                next_frame().await;
                if self.devices.with_untracked(Devices::draft_key) != pending.desktop
                    || !self.current.with_untracked(|s| {
                        s.as_ref()
                            .is_some_and(|s| s.id == pending.session && s.writable)
                    })
                {
                    self.picking.set(false);
                    return;
                }
                let picked = if pending.photos {
                    let mut request = PickRequest::new(true, pending.remaining as u32);
                    request.max_dimension = Some(nsh_core::geometry::DevicePixels(2048));
                    request.quality = Some(Percentage(0.85));
                    pick_images(request).await
                } else {
                    pick_files(
                        FilePickRequest::new(true, pending.remaining as u32)
                            .max_size(MAX_ATTACHMENT_BYTES as u64),
                    )
                    .await
                };
                let count = picked.len();
                let prepared = blocking(move || {
                    picked
                        .into_iter()
                        .filter_map(DraftAttachment::prepare)
                        .collect::<Vec<_>>()
                })
                .await
                .unwrap_or_default();
                self.picking.set(false);
                if count == 0
                    || pending.desktop != self.devices.with_untracked(Devices::draft_key)
                    || !self.current.with_untracked(|s| {
                        s.as_ref()
                            .is_some_and(|s| s.id == pending.session && s.writable)
                    })
                {
                    return;
                }
                let mut files = self.attachments.get_untracked();
                let before = files.len();
                for file in prepared {
                    if !files
                        .iter()
                        .any(|f| f.meta.sha256 == file.meta.sha256 && f.meta.name == file.meta.name)
                    {
                        files.push(file);
                    }
                }
                self.error.set(if files.len() - before < count {
                    crate::i18n::skipped_files().into()
                } else {
                    String::new()
                });
                self.keep_files(pending.session, files);
            })
        });
    }
}

impl Chat {
    pub(super) fn attachment_sheet(self) -> impl IntoElement {
        let row = move |id: &'static str,
                        title: &'static str,
                        detail: &'static str,
                        glyph,
                        photos: Option<bool>| {
            crate::ui::process::chat_button(id)
                .accessibility_label(title)
                .accessibility_hint(detail)
                .w_full()
                .min_h(px(84.))
                .py_3()
                .px_4()
                .flex_row()
                .gap(px(22.))
                .disabled(move || self.pending.get() || self.picking.get())
                .on_press(move || match photos {
                    Some(photos) => self.choose(photos),
                    None => {
                        self.attach_sheet_open.set(false);
                        self.start_voice();
                    }
                })
                .child(icon(glyph, 21., INK))
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            text(title)
                                .text_base()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(INK),
                        )
                        .child(text(detail).text_sm().text_color(MUTED)),
                )
                .child(icon(ICON_CHEVRON_RIGHT, 17., MUTED))
        };
        controls::sheet_body()
            .child(controls::sheet_heading(
                tr("Add to message", "添加到消息"),
                "chat-attach-close",
                self.attach_sheet_open,
                false,
            ))
            .child(row(
                "chat-pick-photos",
                tr("Choose photos", "选择照片"),
                tr("Select from your library", "从照片图库中选择"),
                ICON_IMAGE,
                Some(true),
            ))
            .child(row(
                "chat-pick-files",
                tr("Choose files", "选择文件"),
                tr("Browse documents", "浏览文稿和文件"),
                ICON_FILE,
                Some(false),
            ))
            .child(row(
                "chat-voice-sheet",
                tr("Voice input", "语音输入"),
                tr("Dictate into your draft", "将语音转为草稿文字"),
                voice::ICON_MIC,
                None,
            ))
    }

    pub(super) fn attachment_strip(self) -> impl IntoElement {
        when(
            move || !self.attachments.with(Vec::is_empty),
            move || {
                // Each file retains its own preview and removal action, including mixed batches.
                view()
                    .test_id("chat-attachments")
                    .w_full()
                    .rounded_2xl()
                    .bg(SIDE)
                    .p_3()
                    .gap_1()
                    .child(scroll().horizontal().w_full().h(px(68.)).child(
                        view().flex_row().gap_3().child(each(
                            move || self.attachments.get(),
                            |file: &DraftAttachment| file.meta.id,
                            move |row, _| {
                                let file = row.get_untracked();
                                let id = file.meta.id;
                                let remove_label = crate::i18n::remove_file(&file.meta.name);
                                view()
                                    .w(move || px((window().width.0 - 60.).clamp(224., 326.)))
                                    .flex_row()
                                    .items_center()
                                    .child(self.previews.card(AttachmentView::from(&file), true))
                                    .child(
                                        crate::ui::process::chat_button(&format!(
                                            "chat-attachment-remove-{id}"
                                        ))
                                        .size(px(48.))
                                        .justify_center()
                                        .rounded_full()
                                        .disabled(move || self.pending.get())
                                        .accessibility_label(remove_label)
                                        .on_press(move || self.remove_attachment(id))
                                        .child(icon(ICON_CLOSE, 16., MUTED)),
                                    )
                            },
                        )),
                    ))
                    .child(when(
                        move || self.upload.get().is_some(),
                        move || {
                            nsh_base::progress()
                                .test_id("chat-upload-progress")
                                .w_full()
                                .accessibility_label(tr("Sending attachments", "正在发送附件"))
                                .value(move || self.upload.get().unwrap_or(0) as f32)
                                .track_style(|s| {
                                    s.w_full()
                                        .h(px(6.))
                                        .bg(QUIET)
                                        .overflow_hidden()
                                        .rounded_full()
                                })
                                .indicator_style(|s| s.h_full().rounded_full().bg(BRAND_ORANGE))
                        },
                    ))
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::picker::{PickFuture, PickerBackend};
    use nsh_engine::EngineConfig;
    use nsh_testing::Headless;

    struct Photos;
    impl PickerBackend for Photos {
        fn pick_images(&self, request: PickRequest) -> PickFuture {
            assert_eq!(request.limit, 8);
            assert_eq!(request.max_dimension.unwrap().0, 2048);
            Box::pin(async {
                let png = STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=").unwrap();
                vec![PickedFile::new(
                    "shot.png",
                    "image/png",
                    nsh_core::ImageData::new(png),
                )]
            })
        }
    }

    #[component]
    fn ComposerFixture() -> impl IntoElement {
        let chat = Chat::new(signal(vec![Route::Home]));
        chat.phase.set(Phase::Online);
        chat.capabilities.set(Capabilities {
            attachments: true,
            ..Default::default()
        });
        chat.current.set(Some(Session {
            id: 7,
            title: "Demo".into(),
            agent: "Fake".into(),
            agent_id: None,
            last_message: None,
            status: Status::Idle,
            writable: true,
            pinned: false,
            draft: false,
            updated_at_ms: None,
        }));
        chat.messages.set(
            (1..=60)
                .map(|id| Message::User {
                    thumbnails: vec![],
                    id,
                    text: format!("Earlier message {id}"),
                })
                .collect(),
        );
        view().flex_1().child(chat.conversation()).child(
            button()
                .test_id("ack")
                .child(text("Confirm upload"))
                .on_press(move || {
                    let reply = View::Conversation {
                        session: chat.current.get_untracked().unwrap(),
                        messages: vec![
                            Message::User {
                                thumbnails: vec![],
                                id: 61,
                                text: "Inspect this\nshot.png · 68 B\nnotes.txt · 5 B".into(),
                            },
                            // The acknowledgement can already contain a long reply.
                            Message::Assistant {
                                id: 62,
                                text: "More detail about the image.\n\n".repeat(60),
                                streaming: true,
                            },
                        ],
                        interaction: None,
                        queued: vec![],
                        controls: Box::new(empty_controls()),
                        has_more: false,
                        truncated: false,
                        capabilities: chat.capabilities.get_untracked(),
                    };
                    chat.apply(reply, true);
                }),
        )
    }

    struct Documents;
    impl PickerBackend for Documents {
        fn pick_images(&self, request: PickRequest) -> PickFuture {
            Photos.pick_images(request)
        }
        fn pick_files(&self, _: FilePickRequest) -> PickFuture {
            Box::pin(async {
                vec![PickedFile::new(
                    "notes.txt",
                    "text/plain",
                    nsh_core::ImageData::new(b"hello".to_vec()),
                )]
            })
        }
    }

    #[test]
    fn draft_and_sent_attachments_open_without_losing_the_caption() {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<ComposerFixture>());
        config.picker = Some(Arc::new(Documents));
        let mut app = Headless::start(config).unwrap();
        app.wait_for("id:chat-input").unwrap();
        app.type_text("id:chat-input", "Inspect this").unwrap();
        for kind in ["photos", "files"] {
            app.press("id:chat-attach").unwrap();
            app.press(&format!("id:chat-pick-{kind}")).unwrap();
            app.wait_for(if kind == "photos" {
                "shot.png"
            } else {
                "notes.txt"
            })
            .unwrap();
        }
        for sent in [false, true] {
            if sent {
                app.scroll("id:chat-timeline", px(-1400.)).unwrap();
                app.press("id:ack").unwrap();
                app.wait_for("Inspect this").unwrap();
                app.wait_for("id:sent-image").unwrap();
                assert!(!app.shows("Inspect this\nshot.png · 68 B\nnotes.txt · 5 B"));
            }
            app.press("label:Preview image shot.png").unwrap();
            app.wait_for("id:preview-image").unwrap();
            app.wait_for("68 B  ·  PNG").unwrap();
            let title = app
                .screen()
                .layout("id:preview-title")
                .unwrap()
                .unwrap()
                .bounds;
            let close = app
                .screen()
                .layout("id:preview-close")
                .unwrap()
                .unwrap()
                .bounds;
            assert!(close.right() <= title.origin.x && close.size.width >= px(48.));
            app.press("id:preview-close").unwrap();
            app.press("label:File details notes.txt").unwrap();
            app.wait_for("text:text/plain · 5 B").unwrap();
            app.press(if sent {
                "id:copy-file-name"
            } else {
                "id:file-close"
            })
            .unwrap();
            app.wait_for("Inspect this").unwrap();
        }
        assert_eq!(app.screen().clipboard(), Some("notes.txt"));
    }

    #[test]
    fn photo_selection_and_cancelled_document_picker_preserve_the_draft() {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<ComposerFixture>());
        config.picker = Some(Arc::new(Photos));
        let mut app = Headless::start(config).unwrap();
        app.wait_for("id:chat-input").unwrap();
        app.type_text("id:chat-input", "Inspect this").unwrap();
        app.press("id:chat-attach").unwrap();
        app.press("id:chat-pick-photos").unwrap();
        app.wait_for("shot.png").unwrap();
        app.press("id:chat-attach").unwrap();
        app.press("id:chat-pick-files").unwrap();
        app.wait_for_gone("Preparing files…", Duration::from_secs(2))
            .unwrap();
        app.press("label:Remove attachment shot.png").unwrap();
        app.wait_for_gone("shot.png", Duration::from_secs(2))
            .unwrap();
        app.wait_for("Inspect this").unwrap();
    }
}
