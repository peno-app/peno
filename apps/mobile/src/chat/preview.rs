use super::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

const CACHE_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct AttachmentView {
    pub(super) name: String,
    pub(super) mime: String,
    pub(super) size: String,
    digest: Option<String>,
    #[serde(skip)]
    pub(super) image: Option<SharedString>,
}

impl From<&DraftAttachment> for AttachmentView {
    fn from(file: &DraftAttachment) -> Self {
        Self {
            name: file.meta.name.clone(),
            mime: file.meta.mime.clone(),
            size: format_attachment_size(file.size()),
            digest: file.preview.as_ref().map(|_| file.meta.sha256.clone()),
            image: file.preview.clone(),
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Sent {
    session: u64,
    message: u64,
    body_hash: [u8; 32],
    caption_len: usize,
    files: Vec<AttachmentView>,
}

#[derive(Clone, Copy)]
pub(super) struct Previews {
    session: Memo<Option<u64>>,
    sent: Signal<Vec<Sent>>,
    pub(super) selected: Signal<Option<AttachmentView>>,
    cache: Stored<Option<mpsc::UnboundedSender<CacheJob>>>,
    generation: Stored<u64>,
}

enum CacheJob {
    Load(String, u64),
    Save(String, Sent, Vec<DraftAttachment>),
    Forget(String),
}

// Only the filename, metadata and message fingerprint go in the index. Image
// paths are rebuilt after launch because the iOS sandbox root can change.
fn load_index(dir: &Path) -> Vec<Sent> {
    fs::read(dir.join("index.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn restore_files(dir: &Path) -> Vec<Sent> {
    let mut entries = load_index(dir);
    for file in entries.iter_mut().flat_map(|e| &mut e.files) {
        if let Some(hash) = &file.digest
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            let path = dir.join(hash);
            if path.is_file() {
                file.image = Some(path.to_string_lossy().into_owned().into());
            }
        }
    }
    entries
}

fn save_files(dir: &Path, entry: Sent, files: &[DraftAttachment]) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    for file in files.iter().filter(|f| f.preview.is_some()) {
        let path = dir.join(&file.meta.sha256);
        if !path.exists() {
            let tmp = dir.join("image.tmp");
            fs::write(&tmp, file.data.bytes())?;
            fs::rename(tmp, path)?;
        }
    }
    let mut entries = load_index(dir);
    entries.retain(|e| (e.session, e.message) != (entry.session, entry.message));
    entries.push(entry);
    entries.drain(..entries.len().saturating_sub(64));
    let mut keep = HashSet::new();
    let mut left = CACHE_BYTES as u64;
    for file in entries.iter_mut().rev().flat_map(|e| &mut e.files) {
        let Some(hash) = &file.digest else { continue };
        if keep.contains(hash) {
            continue;
        }
        if hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
            && let Ok(meta) = fs::metadata(dir.join(hash))
            && meta.len() <= left
        {
            left -= meta.len();
            keep.insert(hash.clone());
        } else {
            file.digest = None;
        }
    }
    let tmp = dir.join("index.tmp");
    fs::write(&tmp, serde_json::to_vec(&entries)?)?;
    fs::rename(tmp, dir.join("index.json"))?;
    for item in fs::read_dir(dir)?.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        if name.len() == 64 && !keep.contains(&name) {
            let _ = fs::remove_file(item.path());
        }
    }
    Ok(())
}

fn replayed_images(body: String, thumbnails: Vec<String>) -> (String, Vec<AttachmentView>) {
    if thumbnails.is_empty() || thumbnails.len() > MAX_ATTACHMENTS {
        return (body, vec![]);
    }
    let mut caption = body.as_str();
    let mut files = Vec::new();
    for (index, jpeg) in thumbnails.into_iter().enumerate() {
        let Some(prefix) = caption.strip_suffix("[Image]") else {
            return (body, vec![]);
        };
        if !prefix.is_empty() && !prefix.ends_with('\n')
            || jpeg.len() > 12 * 1024
            || !jpeg.starts_with("/9j/")
        {
            return (body, vec![]);
        }
        caption = prefix.strip_suffix('\n').unwrap_or(prefix);
        files.push(AttachmentView {
            name: format!("image-{}.jpg", index + 1),
            mime: "image/jpeg".into(),
            size: String::new(),
            digest: None,
            image: Some(format!("data:image/jpeg;base64,{jpeg}").into()),
        });
    }
    (caption.to_owned(), files)
}

fn attachment_body(caption: &str, files: &[AttachmentView]) -> String {
    let mut body = caption.to_owned();
    for file in files {
        if !body.is_empty() {
            body.push('\n');
        }
        body.push_str(&format!("{} · {}", file.name, file.size));
    }
    body
}

impl Sent {
    fn matches_body(&self, body: &str) -> bool {
        let matches = |s: &str| self.body_hash == <[u8; 32]>::from(Sha256::digest(s.as_bytes()));
        if matches(body) {
            return true;
        }
        // Replayed images can have placeholders instead of the original filenames.
        // Reconstruct the acknowledged body to validate even pre-existing caches.
        let Some(caption) = body.get(..self.caption_len) else {
            return false;
        };
        let suffix = body[self.caption_len..].trim();
        !self.files.is_empty()
            && self.files.iter().all(|f| f.mime.starts_with("image/"))
            && suffix.lines().eq(self.files.iter().map(|_| "[Image]"))
            && matches(&attachment_body(caption, &self.files))
    }
}

impl Chat {
    pub(super) fn remember_sent_files(self, reply: &View) -> Option<u64> {
        let View::Conversation {
            session, messages, ..
        } = reply
        else {
            return None;
        };
        let files = self
            .attachments
            .with_untracked(|a| a.iter().map(AttachmentView::from).collect::<Vec<_>>());
        if files.is_empty() || self.previews.session.get_untracked() != Some(session.id) {
            return None;
        }
        // The desktop serializes attachments as text. Bind only a new, acknowledged
        // user row, never an arbitrary filename in a transcript or an older send.
        let Some(Message::User { id, text, .. }) = messages
            .iter()
            .rev()
            .find(|m| matches!(m, Message::User { .. }))
        else {
            return None;
        };
        if self
            .messages
            .with_untracked(|rows| rows.last().is_some_and(|m| message_id(m) >= *id))
        {
            return None;
        }
        let caption = self.draft.get_untracked().trim().to_owned();
        let body = attachment_body(&caption, &files);
        let entry = Sent {
            session: session.id,
            message: *id,
            body_hash: Sha256::digest(body.as_bytes()).into(),
            caption_len: caption.len(),
            files,
        };
        if body != *text && !entry.matches_body(text) {
            return None;
        }
        if let Some(key) = self.devices.with_untracked(Devices::draft_key) {
            self.previews.enqueue(CacheJob::Save(
                key,
                entry.clone(),
                self.attachments.get_untracked(),
            ));
        }
        self.previews.sent.update(|entries| {
            entries.push(entry);
            if entries.len() > 64 {
                entries.remove(0);
            }
            // Keep metadata even when an older image has to leave memory.
            let mut left = CACHE_BYTES;
            for file in entries.iter_mut().rev().flat_map(|entry| &mut entry.files) {
                if let Some(src) = &file.image {
                    if src.len() > left {
                        file.image = None;
                    } else {
                        left -= src.len();
                    }
                }
            }
        });
        Some(*id)
    }
}

impl Previews {
    pub(super) fn new(current: Signal<Option<Session>>) -> Self {
        let previews = Self {
            session: computed(move || current.with(|s| s.as_ref().map(|s| s.id))),
            sent: signal(Vec::new()),
            selected: signal(None),
            cache: stored(None),
            generation: stored(0),
        };
        if let Some(root) = nsh_core::cache_dir() {
            let (tx, mut rx) = mpsc::unbounded_channel();
            previews.cache.replace(Some(tx));
            // Serialize disk jobs so an unpair cannot race a pending write.
            spawn(async move {
                while let Some(job) = rx.recv().await {
                    let root = root.join("sent-previews-v1");
                    let result = blocking(move || match job {
                        CacheJob::Load(key, generation) => {
                            Some((generation, restore_files(&root.join(key))))
                        }
                        CacheJob::Save(key, entry, files) => {
                            if let Err(err) = save_files(&root.join(key), entry, &files) {
                                eprintln!("Could not cache sent previews: {err}");
                            }
                            None
                        }
                        CacheJob::Forget(key) => {
                            let _ = fs::remove_dir_all(root.join(key));
                            None
                        }
                    })
                    .await;
                    if let Ok(Some((generation, mut entries))) = result
                        && generation == previews.generation.get()
                        && !entries.is_empty()
                    {
                        previews.sent.update(|current| {
                            entries.append(current);
                            entries.drain(..entries.len().saturating_sub(64));
                            *current = entries;
                        });
                    }
                }
            });
        }
        previews
    }

    fn enqueue(self, job: CacheJob) {
        self.cache.with(|tx| {
            if let Some(tx) = tx {
                let _ = tx.send(job);
            }
        });
    }

    pub(super) fn restore(self, key: Option<String>) {
        if let Some(key) = key {
            self.enqueue(CacheJob::Load(key, self.generation.get()));
        }
    }

    pub(super) fn forget(self, key: &str) {
        self.enqueue(CacheJob::Forget(key.to_owned()));
    }

    pub(super) fn close(self) {
        self.selected.set(None);
    }
    pub(super) fn clear(self) {
        self.generation
            .replace(self.generation.get().wrapping_add(1));
        self.sent.set(Vec::new());
    }

    /// Resolves the caption and attachment cards shown in a user message bubble.
    pub(super) fn bubble_files(self, message: Option<Message>) -> (String, Vec<AttachmentView>) {
        let Some(Message::User {
            id,
            text: body,
            thumbnails,
        }) = message
        else {
            return (String::new(), vec![]);
        };
        let session = self.session.get();
        let entry = self.sent.with(|entries| {
            entries
                .iter()
                .rev()
                .find(|e| Some(e.session) == session && e.message == id && e.matches_body(&body))
                .cloned()
        });
        let matched =
            entry.filter(|e| body.is_char_boundary(e.caption_len) && e.matches_body(&body));
        let (mut caption, mut files) = replayed_images(body.clone(), thumbnails);
        if let Some(e) = matched {
            caption = body[..e.caption_len].to_owned();
            if files.is_empty() {
                files = e.files;
            } else {
                for (replayed, cached) in files.iter_mut().zip(e.files.iter()) {
                    if cached.image.is_some() {
                        *replayed = cached.clone();
                    }
                }
            }
        }
        (caption, files)
    }

    #[cfg(test)]
    pub(super) fn bubble(self, message: Option<Message>) -> impl IntoElement {
        let (caption, files) = self.bubble_files(message);
        view()
            .gap_2()
            .children(files.into_iter().map(|file| self.card(file, false)))
            .child((!caption.is_empty()).then(|| {
                text(caption)
                    .selectable(true)
                    .text_base()
                    .line_height(px(23.))
                    .text_color(INK)
            }))
    }

    #[cfg(test)]
    pub(super) fn card(self, file: AttachmentView, draft: bool) -> impl IntoElement {
        let label = crate::i18n::attachment_action(&file.name, file.image.is_some());
        let trigger = crate::ui::process::chat_button("chat-attachment-preview")
            .accessibility_label(label)
            .rounded_xl()
            .active(|s| s.opacity(0.7));
        let content = if !draft && let Some(src) = file.image.clone() {
            trigger.w(px(184.)).max_w(Percentage(1.)).h(px(184.)).child(
                image(src)
                    .test_id("sent-image")
                    .w_full()
                    .h_full()
                    .rounded_xl()
                    .object_fit(ResizeMode::Cover),
            )
        } else {
            let thumbnail = match file.image.clone() {
                Some(src) => image(src)
                    .test_id("chat-draft-image")
                    .flex_none()
                    .w(px(108.))
                    .h(px(68.))
                    .object_fit(ResizeMode::Cover)
                    .rounded_xl()
                    .into_element(),
                None => view()
                    .size(px(48.))
                    .rounded_xl()
                    .bg(QUIET)
                    .items_center()
                    .justify_center()
                    .child(icon(ICON_FILE, 22., BLUE))
                    .into_element(),
            };
            trigger
                .flex_row()
                .items_center()
                .min_h(px(48.))
                .gap_2()
                .when(draft, |b| b.flex_1().min_w(px(0.)))
                .when(!draft, |b| {
                    b.w(px(224.)).max_w(Percentage(1.)).p_2().bg(PANEL)
                })
                .child(thumbnail)
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.))
                        .gap(px(2.))
                        .child(
                            text(file.name.clone())
                                .truncate()
                                .text_size(px(15.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(INK),
                        )
                        .child(text(file.size.clone()).text_sm().text_color(MUTED)),
                )
                .child((!draft).then(|| icon(ICON_CHEVRON_RIGHT, 16., MUTED)))
        };
        content.on_press(move || {
            dismiss_keyboard();
            self.selected.set(Some(file.clone()));
        })
    }

    #[cfg(test)]
    pub(super) fn overlay(self) -> impl IntoElement {
        dynamic(move || {
            let file = self.selected.get()?;
            let close = move || self.close();
            if let Some(src) = file.image {
                let size = signal(window());
                let failed = signal(false);
                let format = file.mime.trim_start_matches("image/").to_ascii_uppercase();
                let metadata = if file.size.is_empty() {
                    format
                } else {
                    format!("{}  ·  {format}", file.size)
                };
                Some(
                    nsh_base::dialog()
                        .status_bar(nsh_core::StatusBarStyle::Light)
                        .label(tr("Image preview", "图片预览"))
                        .animation(if reduce_motion() {
                            nsh_core::ModalAnimation::None
                        } else {
                            nsh_core::ModalAnimation::Fade
                        })
                        .on_cancel(close)
                        .on_close(close)
                        .child(
                            view()
                                .flex_1()
                                .w_full()
                                .bg(VIEWER)
                                .p_safe_area()
                                .child(
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .px_2()
                                        .min_h_12()
                                        .child(
                                            crate::ui::icon_control("preview-close")
                                                .accessibility_label(tr("Close", "关闭"))
                                                .active(|s| s.bg(IVORY.opacity(0.16)))
                                                .focus_visible(|s| {
                                                    s.outline(px(2.)).outline_color(IVORY)
                                                })
                                                .on_press(close)
                                                .child(icon(ICON_CLOSE, 23., IVORY)),
                                        )
                                        .child(
                                            text(file.name.clone())
                                                .test_id("preview-title")
                                                .role(AccessibilityRole::Header)
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_center()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(IVORY)
                                                .text_size(px(17.)),
                                        )
                                        .child(view().w_12().accessibility_elements_hidden(true)),
                                )
                                .child(
                                    scroll()
                                        .flex_1()
                                        .w_full()
                                        .zoom_range(1., 4.)
                                        .center_content(true)
                                        .on_layout(move |bounds: &Bounds<Points>| {
                                            size.set(bounds.size)
                                        })
                                        .child(
                                            image(src)
                                                .test_id("preview-image")
                                                .w(move || size.get().width)
                                                .h(move || size.get().height)
                                                .object_fit(ResizeMode::Contain)
                                                .on_error(move |_: &str| failed.set(true)),
                                        ),
                                )
                                .child(when(failed, || {
                                    text(tr("Unable to display this image.", "无法显示这张图片。"))
                                        .text_color(IVORY)
                                        .text_center()
                                }))
                                .child(
                                    text(metadata)
                                        .test_id("preview-metadata")
                                        .text_center()
                                        .text_sm()
                                        .text_color(FOG)
                                        .py_6(),
                                ),
                        )
                        .into_element(),
                )
            } else {
                Some(
                    crate::ui::sheet::surface()
                        .default_open(true)
                        .on_close(close)
                        .accessibility_label(tr("File details", "文件详情"))
                        .child(
                            crate::ui::sheet::body()
                                .gap_3()
                                .items_center()
                                .child(icon(ICON_FILE, 36., BLUE))
                                .child(
                                    text(file.name.clone())
                                        .text_center()
                                        .text_color(INK)
                                        .text_size(px(17.))
                                        .font_weight(FontWeight::SEMIBOLD),
                                )
                                .child(
                                    text(format!("{} · {}", file.mime, file.size))
                                        .text_center()
                                        .text_color(MUTED)
                                        .text_sm(),
                                )
                                .child(
                                    text(tr(
                                        "Preview unavailable on this device.",
                                        "此设备暂不支持预览该文件。",
                                    ))
                                    .text_color(MUTED)
                                    .text_sm(),
                                )
                                .child(
                                    view()
                                        .w_full()
                                        .gap_1()
                                        .child(action(
                                            "copy-file-name",
                                            || tr("Copy filename", "复制文件名"),
                                            move || {
                                                drop(set_clipboard_text(file.name.clone()));
                                                close();
                                            },
                                        ))
                                        .child(link("file-close", || tr("Done", "完成"), close)),
                                ),
                        )
                        .into_element(),
                )
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::{CacheLocation, CacheOptions, EngineConfig};
    use nsh_testing::Headless;

    #[component]
    fn RestoreFixture() -> impl IntoElement {
        let previews = Previews::new(signal(Some(Session {
            id: 7,
            title: String::new(),
            agent: "Fake".into(),
            agent_id: None,
            last_message: None,
            status: Status::Idle,
            pinned: false,
            draft: false,
            updated_at_ms: None,
            writable: true,
        })));
        previews.restore(Some("desktop-1".into()));
        let save = move || {
            use base64::Engine;
            let bytes = base64::engine::general_purpose::STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=").unwrap();
            let file = DraftAttachment::prepare(nsh_core::picker::PickedFile::new(
                "shot.png",
                "image/png",
                nsh_core::ImageData::new(bytes),
            ))
            .unwrap();
            let entry = Sent {
                session: 7,
                message: 61,
                body_hash: Sha256::digest("Is that?\nshot.png · 68 B".as_bytes()).into(),
                caption_len: "Is that?".len(),
                files: vec![AttachmentView::from(&file)],
            };
            assert!(entry.matches_body("Is that?\nshot.png · 68 B"));
            assert!(!entry.matches_body("Another?\n[Image]"));
            assert!(!entry.matches_body("Is that?\n[Image]\n[Image]"));
            previews.enqueue(CacheJob::Save("desktop-1".into(), entry, vec![file]));
            previews.restore(Some("desktop-1".into()));
        };
        view()
            .flex_1()
            .child(button().test_id("save").child(text("Save")).on_press(save))
            .child(
                button()
                    .test_id("switch")
                    .child(text("Switch"))
                    .on_press(move || {
                        previews.clear();
                        previews.restore(Some("desktop-2".into()));
                        previews.forget("desktop-1");
                    }),
            )
            .child(dynamic(move || {
                previews.bubble(Some(Message::User {
                    id: 61,
                    text: "Is that?\n[Image]".into(),
                    thumbnails: vec![],
                }))
            }))
            .child(previews.overlay())
    }

    #[component]
    fn EmptyCacheFixture() -> impl IntoElement {
        let previews = Previews::new(signal(None));
        view()
            .flex_1()
            .child(previews.bubble(Some(Message::User {
                id: 1,
                text: "Is this?\n[Image]".into(),
                thumbnails: vec!["/9j/2Q==".into()],
            })))
            .child(previews.overlay())
    }

    #[test]
    fn opens_replayed_preview_without_local_cache() {
        let mut app = Headless::start(EngineConfig::new(nsh_testing::windowed_root::<
            EmptyCacheFixture,
        >()))
        .unwrap();
        app.wait_for("id:sent-image").unwrap();
        app.wait_for("Is this?").unwrap();
        app.press("label:Preview image image-1.jpg").unwrap();
        app.wait_for("id:preview-image").unwrap();
    }

    #[test]
    fn sent_image_reopens_after_engine_restart() {
        let dir = tempfile::tempdir().expect("create test temp dir");
        let dir_path = dir.path().to_path_buf();
        let start = || {
            let mut config = EngineConfig::new(nsh_testing::windowed_root::<RestoreFixture>());
            config.cache = CacheOptions::at(CacheLocation::Dir(dir_path.clone()));
            Headless::start(config).unwrap()
        };
        let mut first = start();
        first.wait_for("id:save").unwrap();
        first.press("id:save").unwrap();
        first.wait_for("id:sent-image").unwrap();
        let cache = fs::read_dir(dir.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path()
            .join("sent-previews-v1/desktop-1");
        let image = restore_files(&cache)[0].files[0].image.clone().unwrap();
        assert_eq!(fs::read(image.as_ref() as &str).unwrap().len(), 68);
        drop(first);
        let mut second = start();
        second.wait_for("id:sent-image").unwrap();
        second.press("label:Preview image shot.png").unwrap();
        second.wait_for("id:preview-image").unwrap();
        second.press("id:preview-close").unwrap();
        second.press("id:switch").unwrap();
        second
            .wait_for_gone("id:sent-image", Duration::from_secs(2))
            .unwrap();
        // Removing a directory emits no UI event for Headless to wait on.
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while cache.exists() && std::time::Instant::now() < deadline {
            second.wait(Duration::from_millis(10)).unwrap();
        }
        assert!(!cache.exists());
        drop(second);
        fs::remove_dir_all(dir).unwrap();
    }
}
