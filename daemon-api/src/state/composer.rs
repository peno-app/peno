//! Composer draft and attachment DTOs shared by the daemon and its clients.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::agent::events::{AttachmentKind, MessageAttachment};

/// Per-session composer draft.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ComposerDraft {
    pub text: String,
    /// Caret in UTF-16 code units (what the input's selection events report).
    pub caret: u32,
    pub attachments: Vec<Attachment>,
    /// Skill token picked from the composer menu at the start of the draft.
    pub picked_skill: Option<String>,
}

impl ComposerDraft {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.attachments.is_empty()
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.caret = 0;
        self.attachments.clear();
        self.picked_skill = None;
    }

    pub fn remove_attachment(&mut self, id: u64) {
        self.attachments.retain(|attachment| attachment.id != id);
    }
}

/// One attached file or pasted image held by the composer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Attachment {
    pub id: u64,
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub kind: AttachmentKind,
    /// Local file path (picked or dropped files).
    pub path: Option<PathBuf>,
    /// Raw bytes for pasted/dropped-in-memory files.
    pub data: Option<Vec<u8>>,
    /// Local path used to render an image thumbnail.
    pub preview: Option<PathBuf>,
}

impl Attachment {
    pub fn preview_uri(&self) -> Option<String> {
        self.preview
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned())
    }

    /// Display metadata for timeline and queued-message snapshots (no bytes).
    pub fn metadata(&self) -> MessageAttachment {
        MessageAttachment {
            name: self.name.clone(),
            mime: self.mime.clone(),
            kind: self.kind,
            size: self.size,
            thumbnail: None,
            preview: self.preview_uri(),
        }
    }
}
