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
