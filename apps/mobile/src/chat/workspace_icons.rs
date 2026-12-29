//! Content-addressed cache and on-demand fetch for image workspace icons.

use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use probe::app::WorkspaceIcon as WireWorkspaceIcon;
use sha2::{Digest, Sha256};
use std::path::PathBuf;

fn cache_dir() -> Option<PathBuf> {
    nsh_core::cache_dir().map(|root| root.join("workspace-icons-v1"))
}

fn valid_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn cached_file(hash: &str) -> Option<String> {
    if !valid_hash(hash) {
        return None;
    }
    let path = cache_dir()?.join(format!("{hash}.png"));
    path.is_file().then(|| path.to_string_lossy().into_owned())
}

impl Chat {
    pub(super) fn collect_missing_workspace_icons(self, workspaces: &[probe::app::Workspace]) {
        let mut cache = self
            .workspace_icon_cache
            .with_untracked(|cache| cache.clone());
        let mut changed = false;
        let mut queue = self.workspace_icon_queue.with(|queue| queue.clone());
        let mut attempted = self
            .workspace_icon_attempted
            .with(|attempted| attempted.clone());
        for workspace in workspaces {
            let Some(WireWorkspaceIcon::Image { hash }) = &workspace.icon else {
                continue;
            };
            if cache.contains_key(hash) {
                continue;
            }
            if let Some(path) = cached_file(hash) {
                cache.insert(hash.clone(), SharedString::from(path));
                changed = true;
                continue;
            }
            if attempted.insert(hash.clone()) {
                queue.push((workspace.id, hash.clone()));
            }
        }
        if changed {
            self.workspace_icon_cache.set(cache);
        }
        self.workspace_icon_queue.replace(queue);
        self.workspace_icon_attempted.replace(attempted);
    }

    pub(super) fn flush_workspace_icons(self) {
        if self.pending.get_untracked() {
            return;
        }
        loop {
            let queue = self.workspace_icon_queue.with(|queue| queue.clone());
            let Some(((workspace, hash), rest)) = queue.split_first() else {
                return;
            };
            self.workspace_icon_queue.replace(rest.to_vec());
            if self
                .workspace_icon_cache
                .with_untracked(|cache| cache.contains_key(hash))
            {
                continue;
            }
            let still_needed = self.workspaces.with_untracked(|workspaces| {
                workspaces
                    .iter()
                    .find(|item| item.id == *workspace)
                    .is_some_and(|item| {
                        matches!(
                            item.icon.as_ref(),
                            Some(WireWorkspaceIcon::Image { hash: current }) if current == hash
                        )
                    })
            });
            if !still_needed {
                continue;
            }
            let hash = hash.clone();
            let workspace = *workspace;
            self.request(Command::LoadWorkspaceIcon { workspace, hash });
            return;
        }
    }

    pub(super) fn apply_workspace_icon(
        self,
        _workspace: u64,
        hash: String,
        mime: String,
        data: String,
    ) {
        if mime != "image/png" || !valid_hash(&hash) {
            return;
        }
        let Ok(bytes) = STANDARD.decode(&data) else {
            return;
        };
        let digest: String = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if !digest.eq_ignore_ascii_case(&hash) {
            return;
        }
        let mut source = None;
        if let Some(dir) = cache_dir() {
            let _ = std::fs::create_dir_all(&dir);
            let path = dir.join(format!("{hash}.png"));
            if std::fs::write(&path, &bytes).is_ok() {
                source = Some(path.to_string_lossy().into_owned());
            }
        }
        let source = source.unwrap_or_else(|| format!("data:image/png;base64,{data}"));
        self.workspace_icon_cache.update(|cache| {
            cache.insert(hash, SharedString::from(source));
        });
    }
}
