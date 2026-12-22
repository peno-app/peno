use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use nsh_core::picker::{FilePickRequest, PickRequest, PickedFile, PickedStatus};
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicU64, Ordering};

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

    fn prepare(file: PickedFile) -> Option<Self> {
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
        self.attach_sheet_open.set(false);
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        let remaining = MAX_ATTACHMENTS.saturating_sub(self.attachments.with_untracked(Vec::len));
        if remaining == 0 || self.pending.get_untracked() || self.picking.get_untracked() {
            return;
        }
        let desktop = self.devices.with_untracked(Devices::draft_key);
        self.picking.set(true);
        self.owner.run(|| {
            spawn(async move {
                let picked = if photos {
                    let mut request = PickRequest::new(true, remaining as u32);
                    request.max_dimension = Some(nsh_core::geometry::DevicePixels(2048));
                    request.quality = Some(Percentage(0.85));
                    pick_images(request).await
                } else {
                    pick_files(
                        FilePickRequest::new(true, remaining as u32)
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
                    || desktop != self.devices.with_untracked(Devices::draft_key)
                    || !self.current.with_untracked(|s| {
                        s.as_ref().is_some_and(|s| s.id == session.id && s.writable)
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
                self.keep_files(session.id, files);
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
        let chat = Chat::new(signal(String::new()), signal(vec![Route::Home]));
        chat.phase.set(Phase::Online);
        chat.capabilities.set(Capabilities {
            attachments: true,
            ..Default::default()
        });
        chat.current.set(Some(Session {
            id: 7,
            title: "Demo".into(),
            agent: "Fake".into(),
            status: Status::Idle,
            writable: true,
            pinned: false,
        }));
        chat.conversation()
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
