use super::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const SCHEMA: u32 = 1;
const DIRECTORY_LIMIT_BYTES: usize = 2 * 1024 * 1024;
const SESSION_LIMIT_BYTES: usize = 2 * 1024 * 1024;
const SESSION_MESSAGE_LIMIT: usize = 200;
const TOTAL_LIMIT_BYTES: u64 = 64 * 1024 * 1024;
const DIRECTORY_PREVIEW_SESSIONS: usize = 100;

pub(super) fn scope_id(raw: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(b"peno-offline-v1\0");
    digest.update(raw.as_bytes());
    hex_digest(digest.finalize())
}

fn session_key(scope: &str, session: u64) -> String {
    let mut digest = Sha256::new();
    digest.update(scope.as_bytes());
    digest.update(b"\0");
    digest.update(session.to_le_bytes());
    hex_digest(digest.finalize())
}

fn hex_digest(bytes: impl AsRef<[u8]>) -> String {
    bytes
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn valid_scope(scope: &str) -> bool {
    !scope.is_empty()
        && scope
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct DirectorySnapshot {
    pub(super) schema: u32,
    pub(super) desktop: String,
    pub(super) saved_at_ms: u64,
    pub(super) active_workspace: u64,
    pub(super) workspace: String,
    pub(super) agent: Option<String>,
    pub(super) agents: Vec<AgentOption>,
    pub(super) workspaces: Vec<probe::app::Workspace>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct ConversationSnapshot {
    pub(super) schema: u32,
    pub(super) desktop: String,
    pub(super) session: u64,
    pub(super) saved_at_ms: u64,
    pub(super) has_more: bool,
    pub(super) truncated: bool,
    pub(super) messages: Vec<Message>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct CacheIndex {
    #[serde(default)]
    schema: u32,
    #[serde(default)]
    entries: BTreeMap<String, IndexEntry>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct IndexEntry {
    bytes: u64,
    saved_at_ms: u64,
    last_access_ms: u64,
    message_count: usize,
}

#[derive(Clone)]
struct CacheStore {
    root: PathBuf,
}

impl CacheStore {
    fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn desktop_dir(&self, scope: &str) -> Option<PathBuf> {
        valid_scope(scope).then(|| self.root.join("desktops").join(scope))
    }

    fn directory_path(&self, scope: &str) -> Option<PathBuf> {
        Some(self.desktop_dir(scope)?.join("directory.json"))
    }

    fn index_path(&self, scope: &str) -> Option<PathBuf> {
        Some(self.desktop_dir(scope)?.join("index.json"))
    }

    fn session_path(&self, scope: &str, key: &str) -> Option<PathBuf> {
        Some(
            self.desktop_dir(scope)?
                .join("sessions")
                .join(format!("{key}.json")),
        )
    }

    fn load_directory(&self, scope: &str) -> Option<DirectorySnapshot> {
        let path = self.directory_path(scope)?;
        let bytes = fs::read(&path).ok()?;
        let snapshot: DirectorySnapshot = match serde_json::from_slice(&bytes) {
            Ok(snapshot) => snapshot,
            Err(_) => {
                let _ = fs::remove_file(&path);
                return None;
            }
        };
        if snapshot.schema != SCHEMA || snapshot.desktop != scope || snapshot.saved_at_ms == 0 {
            let _ = fs::remove_file(&path);
            return None;
        }
        Some(snapshot)
    }

    fn save_directory(&self, scope: &str, snapshot: &DirectorySnapshot) -> io::Result<()> {
        let path = self
            .directory_path(scope)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid cache scope"))?;
        let Some(bytes) = directory_bytes(snapshot, DIRECTORY_LIMIT_BYTES) else {
            let _ = fs::remove_file(&path);
            return Ok(());
        };
        write_atomic(&path, &bytes)
    }

    fn load_session(&self, scope: &str, session: u64) -> Option<ConversationSnapshot> {
        let key = session_key(scope, session);
        let path = self.session_path(scope, &key)?;
        let bytes = fs::read(&path).ok()?;
        let snapshot: ConversationSnapshot = match serde_json::from_slice(&bytes) {
            Ok(snapshot) => snapshot,
            Err(_) => {
                let _ = fs::remove_file(&path);
                return None;
            }
        };
        if snapshot.schema != SCHEMA
            || snapshot.desktop != scope
            || snapshot.session != session
            || snapshot.saved_at_ms == 0
        {
            let _ = fs::remove_file(&path);
            return None;
        }
        self.touch_session(scope, &key, &snapshot);
        Some(snapshot)
    }

    fn touch_session(&self, scope: &str, key: &str, snapshot: &ConversationSnapshot) {
        let Some(index_path) = self.index_path(scope) else {
            return;
        };
        let mut index = load_index(&index_path);
        let now = now_ms();
        index
            .entries
            .entry(key.to_owned())
            .and_modify(|entry| entry.last_access_ms = now)
            .or_insert(IndexEntry {
                bytes: 0,
                saved_at_ms: snapshot.saved_at_ms,
                last_access_ms: now,
                message_count: snapshot.messages.len(),
            });
        index.schema = SCHEMA;
        if let Ok(bytes) = serde_json::to_vec(&index) {
            let _ = write_atomic(&index_path, &bytes);
        }
    }

    fn save_session(&self, scope: &str, snapshot: &ConversationSnapshot) -> io::Result<()> {
        let key = session_key(scope, snapshot.session);
        let path = self
            .session_path(scope, &key)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid cache scope"))?;
        let Some(index_path) = self.index_path(scope) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid cache scope",
            ));
        };
        if snapshot.messages.is_empty() {
            let _ = fs::remove_file(&path);
            let mut index = load_index(&index_path);
            index.entries.remove(&key);
            index.schema = SCHEMA;
            if let Ok(bytes) = serde_json::to_vec(&index) {
                write_atomic(&index_path, &bytes)?;
            }
            self.prune_sessions();
            return Ok(());
        }
        let Some(bytes) = compact_conversation(snapshot, SESSION_LIMIT_BYTES) else {
            let _ = fs::remove_file(&path);
            let mut index = load_index(&index_path);
            index.entries.remove(&key);
            index.schema = SCHEMA;
            if let Ok(entries) = serde_json::to_vec(&index) {
                write_atomic(&index_path, &entries)?;
            }
            self.prune_sessions();
            return Ok(());
        };
        write_atomic(&path, &bytes)?;
        let mut index = load_index(&index_path);
        index.schema = SCHEMA;
        index.entries.insert(
            key,
            IndexEntry {
                bytes: bytes.len().min(u32::MAX as usize) as u64,
                saved_at_ms: snapshot.saved_at_ms,
                last_access_ms: now_ms(),
                message_count: snapshot.messages.len(),
            },
        );
        let index_bytes = serde_json::to_vec(&index)?;
        write_atomic(&index_path, &index_bytes)?;
        self.prune_sessions();
        Ok(())
    }

    fn forget(&self, scope: &str) {
        if let Some(dir) = self.desktop_dir(scope) {
            let _ = fs::remove_dir_all(dir);
        }
    }

    fn prune_sessions(&self) {
        self.prune_sessions_to(TOTAL_LIMIT_BYTES);
    }

    fn prune_sessions_to(&self, limit: u64) {
        let desktops_dir = self.root.join("desktops");
        let Ok(entries) = fs::read_dir(&desktops_dir) else {
            return;
        };
        let mut items: Vec<(PathBuf, String, String, IndexEntry, CacheIndex, PathBuf)> = Vec::new();
        let mut total = 0u64;
        for desktop in entries.flatten() {
            let dir = desktop.path();
            if !dir.is_dir() {
                continue;
            }
            let Some(scope) = dir.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let index_path = dir.join("index.json");
            let index = load_index(&index_path);
            for (key, entry) in &index.entries {
                total = total.saturating_add(entry.bytes);
                items.push((
                    dir.clone(),
                    scope.to_owned(),
                    key.clone(),
                    entry.clone(),
                    index.clone(),
                    index_path.clone(),
                ));
            }
        }
        if total <= limit {
            return;
        }
        items.sort_by_key(|(_, _, _, entry, _, _)| entry.last_access_ms);
        let target = limit / 10 * 9;
        let mut touched: HashMap<String, CacheIndex> = HashMap::new();
        for (_, scope, key, entry, mut index, index_path) in items {
            if total <= target {
                break;
            }
            let _ = fs::remove_file(
                Path::new(&self.root)
                    .join("desktops")
                    .join(&scope)
                    .join("sessions")
                    .join(format!("{key}.json")),
            );
            total = total.saturating_sub(entry.bytes);
            index.entries.remove(&key);
            touched.insert(index_path.to_string_lossy().into_owned(), index);
        }
        for (index_path, index) in touched {
            if let Ok(bytes) = serde_json::to_vec(&index) {
                let _ = write_atomic(Path::new(&index_path), &bytes);
            }
        }
    }
}

fn load_index(path: &Path) -> CacheIndex {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .filter(|index: &CacheIndex| index.schema == SCHEMA)
        .unwrap_or_else(|| CacheIndex {
            schema: SCHEMA,
            entries: BTreeMap::new(),
        })
}

fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let Some(parent) = path.parent() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "cache path has no parent",
        ));
    };
    fs::create_dir_all(parent)?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    match fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = fs::remove_file(&tmp);
            Err(error)
        }
    }
}

fn now_ms() -> u64 {
    chrono::Utc::now().timestamp_millis().max(0) as u64
}

fn directory_bytes(snapshot: &DirectorySnapshot, limit: usize) -> Option<Vec<u8>> {
    if let Ok(bytes) = serde_json::to_vec(snapshot)
        && bytes.len() <= limit
    {
        return Some(bytes);
    }
    let mut trimmed = snapshot.clone();
    let mut sessions: Vec<(u64, u64, u64)> = trimmed
        .workspaces
        .iter()
        .flat_map(|workspace| {
            workspace
                .sessions
                .iter()
                .map(|session| (session.updated_at_ms.unwrap_or(0), workspace.id, session.id))
        })
        .collect();
    sessions.sort_by_key(|left| std::cmp::Reverse(left.0));
    let keep: HashSet<(u64, u64)> = sessions
        .into_iter()
        .take(DIRECTORY_PREVIEW_SESSIONS)
        .map(|(_, workspace, session)| (workspace, session))
        .collect();
    for workspace in &mut trimmed.workspaces {
        for session in &mut workspace.sessions {
            if !keep.contains(&(workspace.id, session.id)) {
                session.last_message = None;
            }
        }
    }
    if let Ok(bytes) = serde_json::to_vec(&trimmed)
        && bytes.len() <= limit
    {
        return Some(bytes);
    }
    for workspace in &mut trimmed.workspaces {
        for session in &mut workspace.sessions {
            session.last_message = None;
        }
    }
    serde_json::to_vec(&trimmed)
        .ok()
        .filter(|bytes| bytes.len() <= limit)
}

fn compact_conversation(snapshot: &ConversationSnapshot, limit: usize) -> Option<Vec<u8>> {
    let mut candidate = snapshot.clone();
    candidate.schema = SCHEMA;
    let mut trimmed = candidate.has_more;
    if candidate.messages.len() > SESSION_MESSAGE_LIMIT {
        let drop = candidate.messages.len() - SESSION_MESSAGE_LIMIT;
        candidate.messages.drain(..drop);
        trimmed = true;
    }
    candidate.has_more = trimmed;
    if let Ok(bytes) = serde_json::to_vec(&candidate)
        && bytes.len() <= limit
    {
        return Some(bytes);
    }
    if let Some(bytes) = find_suffix_fit(&candidate, limit) {
        return Some(bytes);
    }
    for message in &mut candidate.messages {
        if let Message::User { thumbnails, .. } = message {
            thumbnails.clear();
        }
    }
    if let Ok(bytes) = serde_json::to_vec(&candidate)
        && bytes.len() <= limit
    {
        return Some(bytes);
    }
    find_suffix_fit(&candidate, limit)
}

fn find_suffix_fit(snapshot: &ConversationSnapshot, limit: usize) -> Option<Vec<u8>> {
    let len = snapshot.messages.len();
    if len == 0 {
        return None;
    }
    let mut low = 0usize;
    let mut high = len - 1;
    let mut best: Option<Vec<u8>> = None;
    while low <= high {
        let start = (low + high) / 2;
        let mut candidate = snapshot.clone();
        candidate.messages = snapshot.messages[start..].to_vec();
        candidate.has_more = snapshot.has_more || start > 0;
        match serde_json::to_vec(&candidate) {
            Ok(bytes) if bytes.len() <= limit => {
                best = Some(bytes);
                if start == 0 {
                    break;
                }
                high = start - 1;
            }
            _ => low = start + 1,
        }
    }
    best
}

enum CacheJob {
    LoadDirectory {
        scope: String,
        token: u64,
    },
    SaveDirectory {
        scope: String,
        epoch: u64,
        snapshot: DirectorySnapshot,
    },
    LoadSession {
        scope: String,
        session: u64,
        token: u64,
    },
    SaveSession {
        scope: String,
        epoch: u64,
        snapshot: ConversationSnapshot,
    },
    Forget {
        scope: String,
        epoch: u64,
    },
}

impl CacheJob {
    fn epoch(&self) -> Option<(&str, u64)> {
        match self {
            Self::SaveDirectory { scope, epoch, .. }
            | Self::SaveSession { scope, epoch, .. }
            | Self::Forget { scope, epoch, .. } => Some((scope, *epoch)),
            Self::LoadDirectory { .. } | Self::LoadSession { .. } => None,
        }
    }
}

enum CacheResult {
    Directory {
        scope: String,
        token: u64,
        snapshot: Option<DirectorySnapshot>,
    },
    Session {
        scope: String,
        token: u64,
        session: u64,
        snapshot: Option<ConversationSnapshot>,
    },
}

#[derive(Clone, Copy)]
pub(super) struct OfflineCache {
    jobs: Stored<Option<mpsc::UnboundedSender<CacheJob>>>,
    epochs: Stored<HashMap<String, u64>>,
    self_slot: Stored<Option<Chat>>,
}

impl OfflineCache {
    pub(super) fn new(self_slot: Stored<Option<Chat>>) -> Self {
        let cache = Self {
            jobs: stored(None),
            epochs: stored(HashMap::new()),
            self_slot,
        };
        if let Some(root) = nsh_core::cache_dir() {
            let root = root.join("offline-v1");
            let (tx, mut rx) = mpsc::unbounded_channel::<CacheJob>();
            cache.jobs.replace(Some(tx));
            spawn(async move {
                let store = CacheStore::new(root);
                while let Some(job) = rx.recv().await {
                    if let Some((scope, epoch)) = job.epoch()
                        && cache.scope_epoch(scope) != epoch
                    {
                        continue;
                    }
                    let store = store.clone();
                    let result = blocking(move || match job {
                        CacheJob::LoadDirectory { scope, token } => {
                            let snapshot = store.load_directory(&scope);
                            Some(CacheResult::Directory {
                                scope,
                                token,
                                snapshot,
                            })
                        }
                        CacheJob::SaveDirectory {
                            scope, snapshot, ..
                        } => {
                            if let Err(error) = store.save_directory(&scope, &snapshot) {
                                eprintln!("Could not cache desktop directory: {error}");
                            }
                            None
                        }
                        CacheJob::LoadSession {
                            scope,
                            session,
                            token,
                        } => {
                            let snapshot = store.load_session(&scope, session);
                            Some(CacheResult::Session {
                                scope,
                                token,
                                session,
                                snapshot,
                            })
                        }
                        CacheJob::SaveSession {
                            scope, snapshot, ..
                        } => {
                            if let Err(error) = store.save_session(&scope, &snapshot) {
                                eprintln!("Could not cache session messages: {error}");
                            }
                            None
                        }
                        CacheJob::Forget { scope, .. } => {
                            store.forget(&scope);
                            None
                        }
                    })
                    .await;
                    let Ok(Some(result)) = result else {
                        continue;
                    };
                    let Some(chat) = cache.self_slot.with(|slot| *slot) else {
                        continue;
                    };
                    match result {
                        CacheResult::Directory {
                            scope,
                            token,
                            snapshot,
                        } => chat.accept_cached_directory(scope, token, snapshot),
                        CacheResult::Session {
                            scope,
                            token,
                            session,
                            snapshot,
                        } => chat.accept_cached_session(scope, token, session, snapshot),
                    }
                }
            });
        }
        cache
    }

    fn enqueue(self, job: CacheJob) {
        self.jobs.with(|tx| {
            if let Some(tx) = tx {
                let _ = tx.send(job);
            }
        });
    }

    pub(super) fn load_directory(self, scope: String, token: u64) {
        self.enqueue(CacheJob::LoadDirectory { scope, token });
    }

    fn scope_epoch(self, scope: &str) -> u64 {
        self.epochs
            .with(|epochs| epochs.get(scope).copied().unwrap_or(0))
    }

    pub(super) fn save_directory(self, scope: String, snapshot: DirectorySnapshot) {
        let epoch = self.scope_epoch(&scope);
        self.enqueue(CacheJob::SaveDirectory {
            scope,
            epoch,
            snapshot,
        });
    }

    pub(super) fn load_session(self, scope: String, session: u64, token: u64) {
        self.enqueue(CacheJob::LoadSession {
            scope,
            session,
            token,
        });
    }

    pub(super) fn save_session(self, scope: String, snapshot: ConversationSnapshot) {
        let epoch = self.scope_epoch(&scope);
        self.enqueue(CacheJob::SaveSession {
            scope,
            epoch,
            snapshot,
        });
    }

    pub(super) fn forget(self, scope: &str) {
        let scope = scope.to_owned();
        let epoch = self.epochs.with(|epochs| {
            let epoch = epochs.get(&scope).copied().unwrap_or(0).wrapping_add(1);
            epochs.insert(scope.clone(), epoch);
            epoch
        });
        self.enqueue(CacheJob::Forget { scope, epoch });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: u64) -> Session {
        Session {
            id,
            title: format!("Session {id}"),
            agent: "codex".into(),
            agent_id: None,
            status: Status::Idle,
            writable: true,
            pinned: false,
            draft: false,
            updated_at_ms: Some(id),
            last_message: Some(format!("preview {id}")),
        }
    }

    fn directory(scope: &str, sessions: u64) -> DirectorySnapshot {
        DirectorySnapshot {
            schema: SCHEMA,
            desktop: scope.into(),
            saved_at_ms: 1,
            active_workspace: 7,
            workspace: "Work".into(),
            agent: Some("codex".into()),
            agents: vec![AgentOption {
                id: "codex".into(),
                name: "Codex".into(),
            }],
            workspaces: vec![probe::app::Workspace {
                id: 7,
                name: "Work".into(),
                icon: None,
                sessions: (1..=sessions).map(session).collect(),
                truncated: false,
            }],
        }
    }

    fn conversation(scope: &str, session_id: u64, texts: &[String]) -> ConversationSnapshot {
        ConversationSnapshot {
            schema: SCHEMA,
            desktop: scope.into(),
            session: session_id,
            saved_at_ms: 1,
            has_more: false,
            truncated: false,
            messages: texts
                .iter()
                .enumerate()
                .map(|(index, text)| Message::User {
                    id: index as u64 + 1,
                    text: text.clone(),
                    thumbnails: Vec::new(),
                })
                .collect(),
        }
    }

    #[test]
    fn directory_and_session_survive_restart() {
        let dir = tempfile::tempdir().unwrap();
        let store = CacheStore::new(dir.path().join("offline-v1"));
        let scope = scope_id("1:phone:host");
        let saved = directory(&scope, 2);
        store.save_directory(&scope, &saved).unwrap();
        assert_eq!(store.load_directory(&scope), Some(saved));

        let texts = vec!["hello".to_owned(), "world".to_owned()];
        let saved = conversation(&scope, 9, &texts);
        store.save_session(&scope, &saved).unwrap();
        assert_eq!(store.load_session(&scope, 9), Some(saved));
    }

    #[test]
    fn corrupt_or_mismatched_cache_is_a_miss() {
        let dir = tempfile::tempdir().unwrap();
        let store = CacheStore::new(dir.path().join("offline-v1"));
        let scope = scope_id("scope");
        let path = store.directory_path(&scope).unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"{not-json").unwrap();
        assert!(store.load_directory(&scope).is_none());
        assert!(!path.exists());

        let mut wrong = directory(&scope, 1);
        wrong.desktop = "other".into();
        store.save_directory(&scope, &wrong).unwrap();
        assert!(store.load_directory(&scope).is_none());

        let session_path = store.session_path(&scope, &session_key(&scope, 4)).unwrap();
        fs::create_dir_all(session_path.parent().unwrap()).unwrap();
        fs::write(&session_path, b"{}").unwrap();
        assert!(store.load_session(&scope, 4).is_none());
        assert!(!session_path.exists());
    }

    #[test]
    fn conversation_compaction_keeps_newest_suffix_and_sets_has_more() {
        let scope = scope_id("scope");
        let texts: Vec<String> = (0..20).map(|i| format!("message-{i:02}")).collect();
        let snapshot = conversation(&scope, 1, &texts);
        let full = serde_json::to_vec(&snapshot).unwrap().len();
        let limit = full - 80;
        let bytes = compact_conversation(&snapshot, limit).unwrap();
        assert!(bytes.len() <= limit);
        let compacted: ConversationSnapshot = serde_json::from_slice(&bytes).unwrap();
        assert!(compacted.has_more);
        assert!(compacted.messages.len() < snapshot.messages.len());
        assert_eq!(
            message_id(compacted.messages.last().unwrap()),
            message_id(snapshot.messages.last().unwrap())
        );
    }

    #[test]
    fn conversation_compaction_trims_thumbnails_before_giving_up() {
        let scope = scope_id("scope");
        let mut snapshot = conversation(&scope, 1, &["caption".repeat(20).to_owned()]);
        if let Message::User { thumbnails, .. } = &mut snapshot.messages[0] {
            *thumbnails = vec!["A".repeat(64 * 1024)];
        }
        let without_thumbs = {
            let mut clean = snapshot.clone();
            if let Message::User { thumbnails, .. } = &mut clean.messages[0] {
                thumbnails.clear();
            }
            serde_json::to_vec(&clean).unwrap().len()
        };
        let bytes = compact_conversation(&snapshot, without_thumbs + 16).unwrap();
        let compacted: ConversationSnapshot = serde_json::from_slice(&bytes).unwrap();
        assert!(matches!(
            &compacted.messages[0],
            Message::User { thumbnails, .. } if thumbnails.is_empty()
        ));
    }

    #[test]
    fn oversized_single_message_is_not_cached() {
        let scope = scope_id("scope");
        let snapshot = conversation(&scope, 1, &["x".repeat(4096)]);
        assert!(compact_conversation(&snapshot, 256).is_none());
    }

    #[test]
    fn empty_session_removes_old_file_and_forget_removes_desktop() {
        let dir = tempfile::tempdir().unwrap();
        let store = CacheStore::new(dir.path().join("offline-v1"));
        let scope = scope_id("scope");
        store
            .save_session(&scope, &conversation(&scope, 3, &["hello".to_owned()]))
            .unwrap();
        let path = store.session_path(&scope, &session_key(&scope, 3)).unwrap();
        assert!(path.exists());
        store
            .save_session(&scope, &conversation(&scope, 3, &[]))
            .unwrap();
        assert!(!path.exists());
        store.save_directory(&scope, &directory(&scope, 1)).unwrap();
        store.forget(&scope);
        assert!(store.load_directory(&scope).is_none());
    }

    #[test]
    fn lru_pruning_removes_oldest_sessions_first() {
        let dir = tempfile::tempdir().unwrap();
        let store = CacheStore::new(dir.path().join("offline-v1"));
        let scope = scope_id("scope");
        let mut first = conversation(&scope, 1, &["one".to_owned()]);
        first.saved_at_ms = 10;
        let mut second = conversation(&scope, 2, &["two".to_owned()]);
        second.saved_at_ms = 20;
        store.save_session(&scope, &first).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
        store.save_session(&scope, &second).unwrap();
        // Touch the first session so the second is now the least recent.
        std::thread::sleep(std::time::Duration::from_millis(2));
        assert!(store.load_session(&scope, 1).is_some());
        let total = fs::read_dir(store.desktop_dir(&scope).unwrap().join("sessions"))
            .unwrap()
            .flatten()
            .filter_map(|entry| entry.metadata().ok())
            .map(|metadata| metadata.len() + 64)
            .sum::<u64>();
        store.prune_sessions_to(total);
        store.prune_sessions_to(total.saturating_sub(256).max(1));
        assert!(store.load_session(&scope, 1).is_some());
        assert!(store.load_session(&scope, 2).is_none());
    }
}
