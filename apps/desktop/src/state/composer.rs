//! Composer draft model: attachments, trigger detection (`/` commands and
//! `@file` mentions), workspace file indexing, and pure helpers shared by the
//! UI and state layers.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::agent::events::AttachmentKind;
use crate::i18n::{chinese, tr};
use serde::{Deserialize, Serialize};

pub const MAX_ATTACHMENTS: usize = 20;
pub const MAX_IMAGE_BYTES: u64 = 10 * 1024 * 1024;
pub const MAX_FILE_BYTES: u64 = 50 * 1024 * 1024;
const MAX_INDEXED_FILES: usize = 5000;
const MENTION_LIMIT: usize = 8;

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
    pub fn from_daemon(attachment: peno_daemon::state::Attachment) -> Self {
        Attachment {
            id: next_id(),
            name: attachment.name,
            mime: attachment.mime,
            size: attachment.size,
            kind: attachment.kind,
            path: attachment.path,
            data: attachment.data,
            preview: attachment.preview,
        }
    }

    pub fn preview_uri(&self) -> Option<String> {
        self.preview
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned())
    }
}

fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn attachment_kind(name: &str, mime: &str) -> AttachmentKind {
    let mime = mime.to_ascii_lowercase();
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if mime.starts_with("image/")
        || matches!(
            ext.as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "heic" | "tiff"
        )
    {
        return AttachmentKind::Image;
    }
    let text_ext = matches!(
        ext.as_str(),
        "txt"
            | "md"
            | "markdown"
            | "json"
            | "jsonl"
            | "yaml"
            | "yml"
            | "toml"
            | "xml"
            | "csv"
            | "rs"
            | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "py"
            | "go"
            | "java"
            | "kt"
            | "swift"
            | "c"
            | "h"
            | "cc"
            | "cpp"
            | "hpp"
            | "cs"
            | "rb"
            | "php"
            | "sh"
            | "zsh"
            | "bash"
            | "fish"
            | "sql"
            | "html"
            | "css"
            | "scss"
            | "less"
            | "vue"
            | "svelte"
            | "lock"
            | "gitignore"
            | "env"
            | "ini"
            | "conf"
            | "gradle"
            | "dockerfile"
    );
    if mime.starts_with("text/") || text_ext {
        return AttachmentKind::Text;
    }
    AttachmentKind::File
}

fn mime_for_name(name: &str) -> String {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "heic" => "image/heic",
        "tiff" | "tif" => "image/tiff",
        "pdf" => "application/pdf",
        "json" => "application/json",
        "md" | "markdown" => "text/markdown",
        "txt" | "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "java" | "kt" | "swift"
        | "c" | "h" | "cc" | "cpp" | "hpp" | "cs" | "rb" | "php" | "sh" | "zsh" | "bash"
        | "sql" | "html" | "css" | "scss" | "yaml" | "yml" | "toml" | "xml" | "csv" => "text/plain",
        _ => "application/octet-stream",
    }
    .to_owned()
}

fn limit_for(kind: AttachmentKind) -> u64 {
    match kind {
        AttachmentKind::Image => MAX_IMAGE_BYTES,
        AttachmentKind::Text | AttachmentKind::File => MAX_FILE_BYTES,
    }
}

fn limit_message(kind: AttachmentKind) -> String {
    match kind {
        AttachmentKind::Image => tr(
            "Images must be 10 MB or smaller.",
            "图片大小不能超过 10 MB。",
        ),
        AttachmentKind::Text | AttachmentKind::File => tr(
            "Files must be 50 MB or smaller.",
            "文件大小不能超过 50 MB。",
        ),
    }
}

fn preview_cache_path(id: u64, name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("nsh-peno-attachments");
    let _ = fs::create_dir_all(&dir);
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    dir.join(format!("{id}-{safe}"))
}

/// Attach a local file path (picker / drag-drop / pasted file URI).
pub fn add_path(draft: &mut ComposerDraft, workspace: &Path, path: &Path) -> Result<(), String> {
    let _ = workspace;
    let metadata = fs::metadata(path).map_err(|error| {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        if chinese() {
            format!("无法读取 {name}：{error}")
        } else {
            format!("Couldn't read {name}: {error}")
        }
    })?;
    if metadata.is_dir() {
        return Err(tr(
            "Folders can't be attached; pick individual files.",
            "无法附加文件夹，请选择具体文件。",
        ));
    }
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    let mime = mime_for_name(&name);
    let kind = attachment_kind(&name, &mime);
    let max = limit_for(kind);
    if metadata.len() > max {
        return Err(format!("{}{}", format_name(&name), limit_message(kind)));
    }
    if draft.attachments.len() >= MAX_ATTACHMENTS {
        return Err(if chinese() {
            format!("每条消息最多可附加 {MAX_ATTACHMENTS} 个文件。")
        } else {
            format!("You can attach up to {MAX_ATTACHMENTS} files per message.")
        });
    }
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if draft.attachments.iter().any(|existing| {
        existing
            .path
            .as_ref()
            .is_some_and(|p| fs::canonicalize(p).unwrap_or_else(|_| p.clone()) == canonical)
    }) {
        return Err(if chinese() {
            format!("{} 已添加。", format_name(&name))
        } else {
            format!("{} is already attached.", format_name(&name))
        });
    }
    let preview = (kind == AttachmentKind::Image).then(|| canonical.clone());
    draft.attachments.push(Attachment {
        id: next_id(),
        name,
        mime,
        size: metadata.len(),
        kind,
        path: Some(canonical),
        data: None,
        preview,
    });
    Ok(())
}

/// Insert an `@path` directory mention at the draft caret (no-op if the token is already present).
pub fn add_directory_mention(draft: &mut ComposerDraft, workspace: &Path, path: &Path) {
    let prompt = prompt_path(workspace, path);
    let mention_path = if prompt.is_empty() {
        path.to_string_lossy().replace('\\', "/")
    } else {
        prompt
    };
    let token = format_mention(&mention_path);
    let already_present = draft.text.match_indices(&token).any(|(idx, _)| {
        let before_ok = idx == 0
            || draft.text[..idx]
                .chars()
                .next_back()
                .is_some_and(char::is_whitespace);
        let end = idx + token.len();
        let after_ok = end >= draft.text.len()
            || draft.text[end..]
                .chars()
                .next()
                .is_some_and(char::is_whitespace);
        before_ok && after_ok
    });
    if already_present {
        return;
    }
    let caret_byte = utf16_to_byte(&draft.text, draft.caret).min(draft.text.len());
    let before = &draft.text[..caret_byte];
    let after = &draft.text[caret_byte..];
    let lead = before
        .chars()
        .next_back()
        .is_some_and(|ch| !ch.is_whitespace());
    let trail = after
        .chars()
        .next()
        .map(|ch| !ch.is_whitespace())
        .unwrap_or(true);
    let snippet = format!(
        "{}{}{}",
        if lead { " " } else { "" },
        token,
        if trail { " " } else { "" }
    );
    let next = format!("{before}{snippet}{after}");
    let new_caret_byte = before.len() + snippet.len();
    draft.caret = byte_to_utf16(&next, new_caret_byte);
    draft.text = next;
}

/// Attach an in-memory file (clipboard image, promised drag file, or read
/// file bytes).
pub fn add_bytes(
    draft: &mut ComposerDraft,
    name: &str,
    mime: &str,
    data: Vec<u8>,
) -> Result<(), String> {
    let mime = if mime.trim().is_empty() {
        mime_for_name(name)
    } else {
        mime.to_owned()
    };
    let kind = attachment_kind(name, &mime);
    let max = limit_for(kind);
    if data.len() as u64 > max {
        return Err(format!("{}{}", format_name(name), limit_message(kind)));
    }
    if draft.attachments.len() >= MAX_ATTACHMENTS {
        return Err(if chinese() {
            format!("每条消息最多可附加 {MAX_ATTACHMENTS} 个文件。")
        } else {
            format!("You can attach up to {MAX_ATTACHMENTS} files per message.")
        });
    }
    if draft.attachments.iter().any(|existing| {
        existing.name == name
            && existing.size == data.len() as u64
            && existing.mime == mime
            && existing.data.as_deref() == Some(data.as_slice())
    }) {
        return Err(if chinese() {
            format!("{} 已添加。", format_name(name))
        } else {
            format!("{} is already attached.", format_name(name))
        });
    }
    let id = next_id();
    let cache_path = preview_cache_path(id, name);
    let cached = fs::write(&cache_path, &data).ok().map(|_| cache_path);
    let (path, preview) = if kind == AttachmentKind::Image {
        (None, cached)
    } else {
        (cached, None)
    };
    draft.attachments.push(Attachment {
        id,
        name: name.to_owned(),
        mime,
        size: data.len() as u64,
        kind,
        path,
        data: Some(data),
        preview,
    });
    Ok(())
}

/// Attach a local file URI (`file://...`) from a paste/drop event.
pub fn add_uri(draft: &mut ComposerDraft, workspace: &Path, uri: &str) -> Result<(), String> {
    let Some(path) = file_uri_to_path(uri) else {
        return Err(tr(
            "Only local file attachments are supported.",
            "仅支持附加本地文件。",
        ));
    };
    add_path(draft, workspace, &path)
}

pub(crate) fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let url = url::Url::parse(uri).ok()?;
    if url.scheme() != "file" {
        return None;
    }
    url.to_file_path().ok()
}

fn format_name(name: &str) -> String {
    if name.is_empty() {
        String::new()
    } else {
        format!("{name}: ")
    }
}

/// Workspace-relative path for the prompt (falls back to the absolute path).
pub fn prompt_path(workspace: &Path, path: &Path) -> String {
    path.strip_prefix(workspace)
        .ok()
        .map(|relative| relative.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|| path.to_string_lossy().replace('\\', "/"))
}

/// Size label used in attachment chips.
pub fn format_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

// --- Trigger detection (`/` commands and `@file` mentions) ----------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerKind {
    Mention,
    Slash,
    /// `$` skill trigger (Codex).
    Skill,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trigger {
    pub kind: TriggerKind,
    pub query: String,
    /// Byte range in the draft text that the selected suggestion replaces.
    pub start_byte: usize,
    pub end_byte: usize,
}

/// Convert a UTF-16 caret offset into a UTF-8 byte offset clamped to `text`.
pub fn utf16_to_byte(text: &str, caret: u32) -> usize {
    let mut units = 0u32;
    for (byte, ch) in text.char_indices() {
        let len = ch.len_utf16() as u32;
        if units + len > caret {
            return byte;
        }
        units += len;
    }
    text.len()
}

fn byte_to_utf16(text: &str, byte: usize) -> u32 {
    text[..byte.min(text.len())].encode_utf16().count() as u32
}

/// Detect an active `/command` or `@file` trigger at the caret.
pub fn detect_trigger(text: &str, caret: u32) -> Option<Trigger> {
    let caret_byte = utf16_to_byte(text, caret);
    let prefix = &text[..caret_byte];
    let start = prefix
        .char_indices()
        .rev()
        .find(|(_, ch)| ch.is_whitespace())
        .map(|(index, ch)| index + ch.len_utf8())
        .unwrap_or(0);
    let token = &text[start..caret_byte];
    if let Some(query) = token.strip_prefix('/') {
        if query.contains('/') || query.contains('\\') {
            return None;
        }
        // Only command-name characters; stops matching once prose follows.
        if query.chars().any(|ch| ch.is_whitespace()) {
            return None;
        }
        return Some(Trigger {
            kind: TriggerKind::Slash,
            query: query.to_owned(),
            start_byte: start,
            end_byte: caret_byte,
        });
    }
    if let Some(query) = token.strip_prefix('$') {
        if query.contains('/') || query.contains('\\') {
            return None;
        }
        if query.chars().any(|ch| ch.is_whitespace()) {
            return None;
        }
        return Some(Trigger {
            kind: TriggerKind::Skill,
            query: query.to_owned(),
            start_byte: start,
            end_byte: caret_byte,
        });
    }
    if let Some(query) = token.strip_prefix('@') {
        if query.chars().any(|ch| ch.is_whitespace()) {
            return None;
        }
        // `@path:12-20` is a line reference, not a file search query.
        if let Some((_, line)) = query.rsplit_once(':')
            && !line.is_empty()
            && line.chars().all(|ch| ch.is_ascii_digit() || ch == '-')
        {
            return None;
        }
        return Some(Trigger {
            kind: TriggerKind::Mention,
            query: query.to_owned(),
            start_byte: start,
            end_byte: caret_byte,
        });
    }
    None
}

/// Replace the active trigger range with `replacement`; returns the new text
/// and the new caret in UTF-16 units.
pub fn apply_trigger(text: &str, trigger: &Trigger, replacement: &str) -> (String, u32) {
    let start = trigger.start_byte.min(text.len());
    let end = trigger.end_byte.min(text.len()).max(start);
    let mut next = String::with_capacity(text.len() + replacement.len());
    next.push_str(&text[..start]);
    next.push_str(replacement);
    next.push_str(&text[end..]);
    let caret_byte = start + replacement.len();
    let caret = byte_to_utf16(&next, caret_byte);
    (next, caret)
}

/// Put a picked command/skill token at the leading position of a draft,
/// replacing an existing command token while keeping the rest of the message.
pub fn apply_leading_command(text: &str, replacement: &str) -> (String, u32) {
    let indent = text.len() - text.trim_start().len();
    let rest = &text[indent..];
    let token_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let leading = &rest[..token_end];
    let replaces = leading.strip_prefix('/').is_some_and(command_token_body)
        || leading.strip_prefix('$').is_some_and(command_token_body);
    let tail = if replaces {
        rest[token_end..].trim_start()
    } else {
        rest
    };
    let mut next = String::with_capacity(indent + replacement.len() + tail.len());
    next.push_str(&text[..indent]);
    next.push_str(replacement);
    next.push_str(tail);
    let caret = byte_to_utf16(&next, indent + replacement.len());
    (next, caret)
}

fn command_token_body(body: &str) -> bool {
    !body.is_empty() && !body.contains('/') && !body.contains('\\')
}

/// `@path` reference, quoted when the path contains whitespace or quotes.
pub fn format_mention(path: &str) -> String {
    if path.chars().any(char::is_whitespace) || path.contains('"') {
        format!("@\"{}\"", path.replace('"', "\\\""))
    } else {
        format!("@{path}")
    }
}

/// Leading whitespace-free token of a draft (empty for blank drafts).
pub fn leading_token(text: &str) -> &str {
    text.split_whitespace().next().unwrap_or("")
}

/// Parse a leading `/command args` message. Returns `None` for paths such as
/// `/tmp/file.txt`.
pub fn parse_leading_slash(text: &str) -> Option<(&str, &str)> {
    let trimmed = text.trim();
    let rest = trimmed.strip_prefix('/')?;
    let name_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let name = &rest[..name_end];
    if name.is_empty() || name.contains('/') || name.contains('\\') {
        return None;
    }
    let args = rest[name_end..].trim();
    Some((name, args))
}

pub struct LocalCommand {
    pub name: &'static str,
    pub description: &'static str,
}

impl LocalCommand {
    /// Its description in the active interface language.
    pub fn description(&self) -> String {
        match self.name {
            "help" => tr("Show available commands", "显示可用命令"),
            "context" => tr("Show current context usage", "显示当前上下文用量"),
            "clear" => tr("Start a fresh session", "开始一个全新会话"),
            "model" => tr("Choose the model", "选择模型"),
            _ => self.description.to_owned(),
        }
    }
}

/// Local composer commands that never start an agent turn.
pub const LOCAL_COMMANDS: &[LocalCommand] = &[
    LocalCommand {
        name: "help",
        description: "Show available commands",
    },
    LocalCommand {
        name: "context",
        description: "Show current context usage",
    },
    LocalCommand {
        name: "clear",
        description: "Start a fresh session",
    },
    LocalCommand {
        name: "model",
        description: "Choose the model",
    },
];

pub fn local_command(name: &str) -> Option<&'static LocalCommand> {
    LOCAL_COMMANDS
        .iter()
        .find(|command| command.name.eq_ignore_ascii_case(name))
}

// --- Workspace file index for `@file` mentions ----------------------------

/// Walk the workspace for mention candidates, skipping heavy/hidden folders.
pub fn collect_workspace_files(root: &Path, limit: usize) -> Vec<String> {
    let mut files = Vec::new();
    collect_recursive(root, root, limit, &mut files);
    files.sort();
    files
}

fn collect_recursive(root: &Path, dir: &Path, limit: usize, out: &mut Vec<String>) {
    if out.len() >= limit {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    // The final list is sorted once; directory order does not matter here.
    for entry in entries.filter_map(Result::ok) {
        if out.len() >= limit {
            return;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            if name.starts_with('.')
                || matches!(
                    name.as_str(),
                    "node_modules" | "target" | "dist" | "build" | "vendor" | "coverage"
                )
            {
                continue;
            }
            collect_recursive(root, &path, limit, out);
        } else if file_type.is_file()
            && let Ok(relative) = path.strip_prefix(root)
        {
            out.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// Filter and rank workspace files for an `@` query (case-insensitive on
/// ASCII without lowercasing every path on every keystroke).
pub fn filter_workspace_files(files: &[String], query: &str, limit: usize) -> Vec<String> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return files.iter().take(limit).cloned().collect();
    }
    let mut ranked: Vec<(u8, usize, &String)> = files
        .iter()
        .filter_map(|path| {
            let base = path.rsplit('/').next().unwrap_or(path);
            let score = if base.eq_ignore_ascii_case(&q) {
                0
            } else if starts_with_ascii_ci(base, &q) {
                1
            } else if contains_ascii_ci(base, &q) {
                2
            } else if contains_ascii_ci(path, &q) {
                3
            } else {
                return None;
            };
            Some((score, path.len(), path))
        })
        .collect();
    ranked.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(b.2)));
    ranked
        .into_iter()
        .take(limit)
        .map(|(_, _, path)| path.clone())
        .collect()
}

fn starts_with_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle_lower.as_bytes();
    h.len() >= n.len()
        && h[..n.len()]
            .iter()
            .zip(n)
            .all(|(a, b)| a.to_ascii_lowercase() == *b)
}

fn contains_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle_lower.as_bytes();
    if n.is_empty() {
        return true;
    }
    h.windows(n.len()).any(|window| {
        window
            .iter()
            .zip(n)
            .all(|(a, b)| a.to_ascii_lowercase() == *b)
    })
}

pub fn mention_candidates(files: &[String], query: &str) -> Vec<String> {
    filter_workspace_files(files, query, MENTION_LIMIT)
}

/// Index cap for a workspace's cached mention list.
pub fn workspace_file_limit() -> usize {
    MAX_INDEXED_FILES
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "nsh-peno-composer-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_slash_and_mention_triggers_at_caret() {
        let slash = detect_trigger("please /comp", 12).unwrap();
        assert_eq!(slash.kind, TriggerKind::Slash);
        assert_eq!(slash.query, "comp");
        assert_eq!(slash.start_byte, 7);

        let mention = detect_trigger("look at @src/ui", 15).unwrap();
        assert_eq!(mention.kind, TriggerKind::Mention);
        assert_eq!(mention.query, "src/ui");

        assert!(detect_trigger("plain text", 10).is_none());
        assert!(detect_trigger("/src/main.rs", 13).is_none());
        assert!(detect_trigger("mail@example.com", 17).is_none());
        assert!(detect_trigger("@table.tsx:12", 13).is_none());

        let skill = detect_trigger("run $dep", 8).unwrap();
        assert_eq!(skill.kind, TriggerKind::Skill);
        assert_eq!(skill.query, "dep");
        assert_eq!(skill.start_byte, 4);
    }

    #[test]
    fn leading_token_matches_the_preceding_draft() {
        assert_eq!(leading_token("  /clear args"), "/clear");
        assert_eq!(leading_token("$deploy"), "$deploy");
        assert_eq!(leading_token("   "), "");
    }

    #[test]
    fn applying_trigger_replaces_the_range_and_updates_caret() {
        let text = "check @sr now";
        let trigger = detect_trigger("check @sr", 9).unwrap();
        let (next, caret) = apply_trigger(text, &trigger, "@src/main.rs ");
        assert_eq!(next, "check @src/main.rs  now");
        assert_eq!(caret, "check @src/main.rs ".encode_utf16().count() as u32);
    }

    #[test]
    fn applying_leading_command_inserts_or_replaces_the_first_token() {
        let (next, caret) = apply_leading_command("", "/deploy ");
        assert_eq!(next, "/deploy ");
        assert_eq!(caret, "/deploy ".encode_utf16().count() as u32);

        let (next, caret) = apply_leading_command("fix the build", "/deploy ");
        assert_eq!(next, "/deploy fix the build");
        assert_eq!(caret, "/deploy ".encode_utf16().count() as u32);

        let (next, _) = apply_leading_command("/old task", "/deploy ");
        assert_eq!(next, "/deploy task");

        let (next, _) = apply_leading_command("$old task", "$deploy ");
        assert_eq!(next, "$deploy task");

        let (next, _) = apply_leading_command("/tmp/file fix", "/deploy ");
        assert_eq!(next, "/deploy /tmp/file fix");
    }

    #[test]
    fn formats_mentions_and_parses_slash_commands() {
        assert_eq!(format_mention("src/main.rs"), "@src/main.rs");
        assert_eq!(format_mention("my file.txt"), "@\"my file.txt\"");
        assert_eq!(parse_leading_slash("  /help me"), Some(("help", "me")));
        assert_eq!(parse_leading_slash("/tmp/a.txt"), None);
        assert_eq!(parse_leading_slash("hello /help"), None);
        assert!(local_command("context").is_some());
    }

    #[test]
    fn attaches_paths_and_deduplicates_them() {
        let dir = temp_dir("attachments");
        let file = dir.join("note.txt");
        fs::write(&file, "hello").unwrap();
        let mut draft = ComposerDraft::default();
        add_path(&mut draft, &dir, &file).unwrap();
        assert_eq!(draft.attachments.len(), 1);
        assert_eq!(draft.attachments[0].kind, AttachmentKind::Text);
        assert!(add_path(&mut draft, &dir, &file).is_err());
        draft.remove_attachment(draft.attachments[0].id);
        assert!(draft.attachments.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pasted_images_validate_size_and_dedupe() {
        let mut draft = ComposerDraft::default();
        add_bytes(&mut draft, "shot.png", "image/png", vec![1, 2, 3]).unwrap();
        assert_eq!(draft.attachments[0].kind, AttachmentKind::Image);
        assert!(draft.attachments[0].preview.is_some());
        assert!(add_bytes(&mut draft, "shot.png", "image/png", vec![1, 2, 3]).is_err());
        assert!(
            add_bytes(
                &mut draft,
                "big.png",
                "image/png",
                vec![0; (MAX_IMAGE_BYTES + 1) as usize]
            )
            .is_err()
        );
    }

    #[test]
    fn indexes_and_ranks_workspace_files() {
        let dir = temp_dir("files");
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::create_dir_all(dir.join("node_modules/pkg")).unwrap();
        fs::write(dir.join("src/main.rs"), "").unwrap();
        fs::write(dir.join("README.md"), "").unwrap();
        fs::write(dir.join("node_modules/pkg/index.js"), "").unwrap();
        let files = collect_workspace_files(&dir, 100);
        assert_eq!(
            files,
            vec!["README.md".to_owned(), "src/main.rs".to_owned()]
        );
        let ranked = mention_candidates(&files, "main");
        assert_eq!(ranked, vec!["src/main.rs".to_owned()]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_file_uris_by_url_standard() {
        assert_eq!(
            file_uri_to_path("file:///tmp/a%20b"),
            Some(PathBuf::from("/tmp/a b"))
        );
        assert_eq!(
            file_uri_to_path("file://localhost/tmp/a%20b"),
            Some(PathBuf::from("/tmp/a b"))
        );
        assert_eq!(
            file_uri_to_path("FILE:///tmp/peno%20folder/%E4%B8%AD%E6%96%87"),
            Some(PathBuf::from("/tmp/peno folder/中文"))
        );
        assert_eq!(file_uri_to_path("https://localhost/tmp/a"), None);
        #[cfg(not(windows))]
        assert_eq!(file_uri_to_path("file://remotehost/tmp/a"), None);
    }

    #[test]
    fn adds_workspace_root_mention_with_absolute_fallback_path() {
        let base = temp_dir("root-mention");
        let plain_ws = base.join("plain-ws");
        let spaced_ws = base.join("根 目录 ws");
        fs::create_dir_all(&plain_ws).unwrap();
        fs::create_dir_all(&spaced_ws).unwrap();
        let plain_ws = fs::canonicalize(&plain_ws).unwrap();
        let spaced_ws = fs::canonicalize(&spaced_ws).unwrap();

        let mut plain = ComposerDraft::default();
        add_directory_mention(&mut plain, &plain_ws, &plain_ws);
        assert_eq!(plain.text, format!("@{} ", plain_ws.to_string_lossy()));
        assert_eq!(plain.caret, plain.text.encode_utf16().count() as u32);

        let mut spaced = ComposerDraft::default();
        add_directory_mention(&mut spaced, &spaced_ws, &spaced_ws);
        assert_eq!(
            spaced.text,
            format!("{} ", format_mention(&spaced_ws.to_string_lossy()))
        );
        assert_ne!(spaced.text.trim(), "@");
        assert_eq!(spaced.caret, spaced.text.encode_utf16().count() as u32);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn adds_directory_mention_at_caret_with_spacing_and_dedup() {
        let base = temp_dir("dir-mention");
        let workspace = base.join("ws");
        let inner = workspace.join("crates").join("core");
        fs::create_dir_all(&inner).unwrap();
        let external = base.join("外部 folder");
        fs::create_dir_all(&external).unwrap();

        let mut draft = ComposerDraft::default();
        add_directory_mention(&mut draft, &workspace, &inner);
        assert_eq!(draft.text, "@crates/core ");
        assert_eq!(draft.caret, draft.text.encode_utf16().count() as u32);
        let before = draft.clone();
        add_directory_mention(&mut draft, &workspace, &inner);
        assert_eq!(draft, before, "duplicate mention is not inserted twice");

        let mut quoted = ComposerDraft::default();
        add_directory_mention(&mut quoted, &workspace, &external);
        assert_eq!(
            quoted.text,
            format!("{} ", format_mention(&external.to_string_lossy()))
        );
        assert!(quoted.text.starts_with("@\"") && quoted.text.contains("外部 folder"));
        let before = quoted.clone();
        add_directory_mention(&mut quoted, &workspace, &external);
        assert_eq!(quoted, before, "quoted mention is not inserted twice");

        let mut middle = ComposerDraft {
            text: "hello world".to_owned(),
            caret: 5,
            ..Default::default()
        };
        add_directory_mention(&mut middle, &workspace, &inner);
        assert_eq!(middle.text, "hello @crates/core world");
        assert_eq!(
            middle.caret,
            "hello @crates/core".encode_utf16().count() as u32
        );

        let mut emoji = ComposerDraft {
            text: "hi 👋".to_owned(),
            caret: 5,
            ..Default::default()
        };
        add_directory_mention(&mut emoji, &workspace, &inner);
        assert_eq!(emoji.text, "hi 👋 @crates/core ");
        let _ = fs::remove_dir_all(&base);
    }
}
