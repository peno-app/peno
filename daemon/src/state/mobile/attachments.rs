//! Phone attachment upload buffering and validation.

use super::SharedWorkspace;

use peno_relay_probe::app::Problem;

#[derive(Default)]
pub(super) struct IncomingAttachments {
    files: std::collections::HashMap<u64, IncomingFile>,
    total_bytes: usize,
    expected_count: usize,
}

impl IncomingAttachments {
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }
}

struct IncomingFile {
    name: String,
    mime: String,
    expected: usize,
    sha256: String,
    total: u32,
    next: u32,
    data: Vec<u8>,
}

impl SharedWorkspace {
    pub(crate) fn receive_phone_frame(
        &self,
        frame: peno_relay_probe::app::PhoneFrame,
    ) -> Result<(), Problem> {
        use base64::Engine;
        if let peno_relay_probe::app::PhoneFrame::AttachmentStart { meta, total } = frame {
            if !meta.valid()
                || self.open.is_none()
                || total as usize
                    != (meta.size as usize).div_ceil(peno_relay_probe::app::ATTACHMENT_CHUNK_BYTES)
            {
                return Err(Problem::InvalidPrompt);
            }
            let mut incoming = self.incoming.borrow_mut();
            if incoming.files.contains_key(&meta.id)
                || incoming.files.len() >= peno_relay_probe::app::MAX_ATTACHMENTS
                || incoming.total_bytes + meta.size as usize
                    > peno_relay_probe::app::MAX_ATTACHMENTS
                        * peno_relay_probe::app::MAX_ATTACHMENT_BYTES
            {
                return Err(Problem::InvalidPrompt);
            }
            incoming.total_bytes += meta.size as usize;
            incoming.expected_count += 1;
            incoming.files.insert(
                meta.id,
                IncomingFile {
                    name: meta.name,
                    mime: meta.mime,
                    expected: meta.size as usize,
                    sha256: meta.sha256,
                    total,
                    next: 0,
                    data: Vec::with_capacity(meta.size as usize),
                },
            );
            return Ok(());
        }
        let peno_relay_probe::app::PhoneFrame::AttachmentChunk {
            id,
            index,
            total,
            data,
        } = frame
        else {
            return Err(Problem::InvalidPrompt);
        };
        if total == 0
            || index >= total
            || data.len() > peno_relay_probe::app::ATTACHMENT_CHUNK_BYTES.div_ceil(3) * 4
        {
            return Err(Problem::InvalidPrompt);
        }
        let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(data)
            .map_err(|_| Problem::InvalidPrompt)?;
        if bytes.is_empty() || bytes.len() > peno_relay_probe::app::ATTACHMENT_CHUNK_BYTES {
            return Err(Problem::InvalidPrompt);
        }
        let mut incoming = self.incoming.borrow_mut();
        let Some(file) = incoming.files.get_mut(&id) else {
            return Err(Problem::InvalidPrompt);
        };
        if file.total != total
            || file.next != index
            || bytes.len()
                != (file.expected - file.data.len())
                    .min(peno_relay_probe::app::ATTACHMENT_CHUNK_BYTES)
        {
            return Err(Problem::InvalidPrompt);
        }
        file.data.extend_from_slice(&bytes);
        file.next += 1;
        Ok(())
    }

    pub(crate) fn clear_incoming_attachments(&self) {
        self.incoming.borrow_mut().clear();
    }

    pub(super) fn take_attachments(
        &self,
        metadata: &[peno_relay_probe::app::AttachmentMeta],
    ) -> Result<Vec<crate::agent::events::InputAttachment>, Problem> {
        use sha2::{Digest, Sha256};
        let mut incoming = self.incoming.take();
        if metadata.is_empty()
            || metadata.len() > peno_relay_probe::app::MAX_ATTACHMENTS
            || metadata.len() != incoming.expected_count
        {
            return Err(Problem::InvalidPrompt);
        }
        let mut attachments = Vec::with_capacity(metadata.len());
        for meta in metadata {
            let Some(file) = incoming.files.remove(&meta.id) else {
                return Err(Problem::InvalidPrompt);
            };
            if file.next != file.total
                || file.data.len() != file.expected
                || file.sha256 != meta.sha256
                || !Sha256::digest(&file.data)
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>()
                    .eq_ignore_ascii_case(&meta.sha256)
                || file.name != meta.name
                || file.mime != meta.mime
                || file.expected as u64 != meta.size
            {
                return Err(Problem::InvalidPrompt);
            }
            let kind = if file.mime.starts_with("image/") {
                crate::agent::events::AttachmentKind::Image
            } else if file.mime.starts_with("text/")
                || file.name.rsplit('.').next().is_some_and(|ext| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "md" | "txt"
                            | "json"
                            | "jsonl"
                            | "csv"
                            | "rs"
                            | "ts"
                            | "tsx"
                            | "js"
                            | "py"
                            | "go"
                            | "toml"
                            | "yaml"
                            | "yml"
                    )
                })
            {
                crate::agent::events::AttachmentKind::Text
            } else {
                crate::agent::events::AttachmentKind::File
            };
            attachments.push(crate::agent::events::InputAttachment {
                name: file.name,
                mime: file.mime,
                kind,
                path: None,
                data: Some(file.data),
            });
        }
        Ok(attachments)
    }
}

// Providers without inline file support need a host-generated path, never a phone path.
pub(super) fn stage_files(
    files: Vec<crate::agent::events::InputAttachment>,
) -> std::io::Result<(tempfile::TempDir, Vec<super::super::Attachment>)> {
    use std::io::Write;
    let dir = tempfile::Builder::new().prefix("peno-").tempdir()?;
    let mut result = Vec::new();
    for (index, file) in files.into_iter().enumerate() {
        let safe: String = file
            .name
            .chars()
            .take(180)
            .map(|c| {
                if c.is_ascii_alphanumeric() || "._-".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let path = dir.path().join(format!("{index}-{safe}"));
        let data = file.data.unwrap_or_default();
        std::fs::File::create_new(&path)?.write_all(&data)?;
        let image = file.kind == crate::agent::events::AttachmentKind::Image;
        result.push(super::super::Attachment {
            id: index as u64 + 1,
            name: file.name,
            kind: file.kind,
            mime: file.mime,
            size: data.len() as u64,
            preview: image.then(|| path.clone()),
            path: Some(path),
            data: image.then_some(data),
        });
    }
    Ok((dir, result))
}

// Never resolve a client-supplied ID against the global runtime map alone.
