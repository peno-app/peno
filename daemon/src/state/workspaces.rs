//! Workspace state: opening folders, files, settings, icons, collapse state and Git checkout.

use super::*;

pub(crate) fn fetch_github_avatar(
    owner: &str,
    proxy: Option<crate::proxy::ProxyConfig>,
) -> Result<Vec<u8>, String> {
    let url = format!("https://github.com/{owner}.png?size=128");
    let agent = crate::quota::http_agent(proxy.as_ref(), &url);
    let mut response = agent
        .get(&url)
        .header("Accept", "image/*")
        .call()
        .map_err(|error| {
            if crate::i18n::chinese() {
                format!("无法获取仓库图标：{error}")
            } else {
                format!("Couldn't fetch the repository icon: {error}")
            }
        })?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(if crate::i18n::chinese() {
            format!("GitHub 返回 HTTP {status}")
        } else {
            format!("GitHub returned HTTP {status}")
        });
    }
    if let Some(mime) = response.body().mime_type()
        && !mime.starts_with("image/")
    {
        return Err(tr(
            "GitHub did not return an image.",
            "GitHub 返回的内容不是图片。",
        )
        .to_owned());
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(2 * 1024 * 1024)
        .read_to_vec()
        .map_err(|error| {
            if crate::i18n::chinese() {
                format!("无法读取仓库图标：{error}")
            } else {
                format!("Couldn't read the repository icon: {error}")
            }
        })?;
    if bytes.is_empty() {
        return Err(tr("The repository icon was empty.", "仓库图标为空。").to_owned());
    }
    Ok(bytes)
}

pub(crate) fn workspace_image_extension(bytes: &[u8]) -> Option<&'static str> {
    use image::ImageFormat;
    match image::guess_format(bytes).ok()? {
        ImageFormat::Png => Some("png"),
        ImageFormat::Jpeg => Some("jpg"),
        ImageFormat::WebP => Some("webp"),
        ImageFormat::Gif => Some("gif"),
        _ => None,
    }
}

impl Store {
    /// Cached file list for a workspace, walking it on first use.
    pub fn workspace_files(&self, workspace: WorkspaceModel) -> Vec<String> {
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        if let Some(files) = self.cached_workspace_files(&path) {
            return files;
        }
        let files = composer::collect_workspace_files(&path, composer::workspace_file_limit());
        self.cache_workspace_files_at(path, files.clone());
        files
    }

    pub(crate) fn cached_workspace_files(&self, path: &Path) -> Option<Vec<String>> {
        self.inner
            .with(|i| i.file_index.borrow().get(path).cloned())
    }

    pub(crate) fn cache_workspace_files_at(&self, path: PathBuf, files: Vec<String>) {
        self.inner
            .with(|i| i.file_index.borrow_mut().insert(path, files));
    }

    /// Ranked `@file` mention candidates for the active workspace. The cached
    /// index is queried in place, without cloning every path on each keystroke.
    pub fn search_workspace_files(&self, workspace: WorkspaceModel, query: &str) -> Vec<String> {
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        if self.cached_workspace_files(&path).is_none() {
            let files = composer::collect_workspace_files(&path, composer::workspace_file_limit());
            self.cache_workspace_files_at(path.clone(), files);
        }
        self.inner.with(|i| {
            i.file_index
                .borrow()
                .get(&path)
                .map(|files| composer::mention_candidates(files, query))
                .unwrap_or_default()
        })
    }

    pub(crate) fn cached_agent_skills(
        &self,
        path: &Path,
        kind: ProviderKind,
    ) -> Option<Vec<skills::AgentSkill>> {
        let key = (path.to_path_buf(), kind);
        self.inner
            .with(|i| i.skill_index.borrow().get(&key).cloned())
    }

    pub(crate) fn cache_agent_skills_at(
        &self,
        path: PathBuf,
        kind: ProviderKind,
        found: Vec<skills::AgentSkill>,
    ) {
        self.inner
            .with(|i| i.skill_index.borrow_mut().insert((path, kind), found));
    }

    /// Cached skill catalog for a workspace and provider, scanning on first use.
    pub fn agent_skills(
        &self,
        workspace: WorkspaceModel,
        kind: ProviderKind,
    ) -> Vec<skills::AgentSkill> {
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        if let Some(skills) = self.cached_agent_skills(&path, kind) {
            return skills;
        }
        let found = skills::discover_skills(&path, kind);
        self.cache_agent_skills_at(path, kind, found.clone());
        found
    }

    /// Show the folder picker and add the chosen folder to the workspace list.
    pub fn open_folder_dialog(&self) {}

    /// Add a workspace folder (or select it if it already exists).
    pub fn add_workspace(&self, path: PathBuf) -> bool {
        if !path.is_dir() {
            return false;
        }
        self.close_automations();
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        let existing = self.workspaces_signal().with_untracked(|list| {
            // Activation indexes the full list, including hidden bot workspaces.
            list.iter().position(|w| {
                w.bot_owner.is_none() && Path::new(w.path.get_untracked().as_ref()) == path
            })
        });
        let index = match existing {
            Some(index) => index,
            None => {
                self.discard_leaving_workspace_draft(None);
                self.push_workspace(
                    path,
                    Vec::new(),
                    true,
                    WorkspaceIcon::None,
                    None,
                    false,
                    None,
                    None,
                );
                self.workspaces_signal().with_untracked(Vec::len) - 1
            }
        };
        self.activate_workspace(index, true);
        if let Some(workspace) = self
            .workspaces_signal()
            .with_untracked(|list| list.get(index).copied())
        {
            self.schedule_icon_discovery(workspace);
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_workspace(
        &self,
        path: PathBuf,
        session_ids: Vec<RestoredSession>,
        select: bool,
        icon: WorkspaceIcon,
        name: Option<String>,
        collapsed: bool,
        bot_owner: Option<u64>,
        last_selection: Option<SessionSelection>,
    ) {
        let path_text: SharedString = path.to_string_lossy().into_owned().into();
        let sessions: Vec<SessionEntry> = session_ids
            .into_iter()
            .map(|session| {
                let saved_model = session.model.clone();
                let saved_effort = session.effort.clone();
                let mut effort_by_model = session.efforts_by_model;
                let entry = self.create_session_entry(
                    &path,
                    Some(session.id),
                    false,
                    session.kind,
                    session.title,
                    session.title_source,
                    session.title_stage,
                    session.updated_at,
                    session.model,
                    session.effort,
                    session.permission_mode,
                    session.context_tokens,
                    session.context_window,
                    session.pinned,
                    session.archived,
                    false,
                );
                if let (Some(model), Some(effort)) = (&saved_model, &saved_effort) {
                    let key = effort_map_key(session.kind, model);
                    effort_by_model
                        .entry(key)
                        .or_insert_with(|| Some(effort.clone()));
                }
                entry.model.effort_by_model.set(effort_by_model);
                if let Some(automation_id) = session.automation_id {
                    entry
                        .model
                        .meta
                        .update(|meta| meta.automation_id = Some(automation_id));
                }
                entry
                    .model
                    .meta
                    .update(|meta| meta.model_log = session.model_log);
                if session.bot_id.is_some() || session.bot_home {
                    entry.model.meta.update(|meta| {
                        meta.bot_id = session.bot_id;
                        meta.bot_home = session.bot_home;
                    });
                }
                if let Some(preview) = session.preview {
                    entry
                        .model
                        .meta
                        .update(|meta| meta.last_message_preview = Some(preview));
                }
                entry
            })
            .collect();
        let first = sessions.first().map(|entry| entry.id);
        let id = self.inner.with(|i| {
            let id = i.next_workspace_id;
            i.next_workspace_id += 1;
            id
        });
        let checkout = git::read_checkout(&path);
        let name: Option<SharedString> = name
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .map(SharedString::from);
        let icon_thumb = self.build_workspace_thumb(&icon);
        let (path, sessions_signal, active, git_branch, icon, icon_thumb, name) =
            self.owner.run(|| {
                (
                    signal(path_text),
                    signal(sessions),
                    signal(first),
                    signal(checkout),
                    signal(icon),
                    signal(icon_thumb),
                    signal(name),
                )
            });
        let collapsed = self.owner.run(|| signal(collapsed));
        let last_selection = self.owner.run(|| signal(last_selection));
        let workspace = WorkspaceModel {
            id,
            path,
            bot_owner,
            sessions: sessions_signal,
            active,
            git: git_branch,
            icon,
            icon_thumb,
            name,
            collapsed,
            last_selection,
        };
        self.workspaces_signal().update(|list| list.push(workspace));
        if select {
            let index = self.workspaces_signal().with_untracked(Vec::len) - 1;
            self.active_workspace_signal().set(Some(index));
        }
    }

    /// Make a workspace current and make sure its active session history is loaded.
    pub(super) fn activate_workspace(&self, index: usize, save: bool) {
        let Some(workspace) = self
            .workspaces_signal()
            .with_untracked(|list| list.get(index).copied())
        else {
            return;
        };
        self.discard_leaving_workspace_draft(Some(index));
        self.active_workspace_signal().set(Some(index));
        // Bootstrap already read the checkout while building the workspace.
        if save {
            self.refresh_git_checkout(workspace);
        }
        // Create a session when there is none; bot home workspaces own their
        // single Home chat instead of generic project drafts.
        if workspace.bot_owner.is_none() && workspace.sessions.with_untracked(Vec::is_empty) {
            let selection = self.new_session_selection(Some(workspace));
            self.new_session_in(workspace, selection);
        }
        let selected = workspace.active.get_untracked().or_else(|| {
            workspace
                .sessions
                .with_untracked(|list| list.first().map(|e| e.id))
        });
        self.select_session_with_save(selected, false);
        if save {
            self.save_state();
        }
    }

    pub fn workspace_by_id(&self, id: WorkspaceId) -> Option<WorkspaceModel> {
        self.workspaces_signal()
            .with_untracked(|list| list.iter().copied().find(|workspace| workspace.id == id))
    }

    /// Remove a workspace from the sidebar and persisted state. The folder on
    /// disk and provider session histories stay untouched.
    pub fn remove_workspace(&self, id: WorkspaceId) {
        let Some(workspace) = self.workspace_by_id(id) else {
            return;
        };
        if workspace.bot_owner.is_some() {
            return;
        }
        let Some(index) = self
            .workspaces_signal()
            .with_untracked(|list| list.iter().position(|candidate| candidate.id == id))
        else {
            return;
        };
        if self.workspace_settings_signal().get_untracked() == Some(id) {
            self.close_workspace_settings();
        }
        let entries = workspace.sessions.with_untracked(|list| list.clone());
        for entry in &entries {
            self.finish_automation_run_for_session(
                entry.id,
                AutomationRunStatus::Failed,
                Some(tr("The workspace was removed.", "工作区已移除。")),
            );
        }
        self.inner.with(|i| {
            for entry in &entries {
                i.runtime.remove(&entry.id);
            }
        });
        for entry in &entries {
            entry.model.dispose();
        }
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        self.inner.with(|i| {
            i.file_index.borrow_mut().remove(&path);
            i.skill_index
                .borrow_mut()
                .retain(|(key, _), _| key != &path);
        });
        if let WorkspaceIcon::Image(icon) = workspace.icon.get_untracked()
            && let Some(icons_dir) = self
                .inner
                .with(|i| i.data_dir.clone())
                .map(|dir| dir.join("workspace-icons"))
            && Path::new(&icon).parent() == Some(icons_dir.as_path())
        {
            let _ = std::fs::remove_file(&icon);
        }
        self.workspaces_signal()
            .update(|list| list.retain(|candidate| candidate.id != id));
        workspace.dispose();
        let active = self.active_workspace_signal();
        match active.get_untracked() {
            Some(current) if current == index => {
                let next = self.workspaces_signal().with_untracked(|list| {
                    list.iter()
                        .enumerate()
                        .filter(|(_, candidate)| candidate.bot_owner.is_none())
                        .map(|(candidate_index, _)| candidate_index)
                        .min_by_key(|&candidate_index| candidate_index.abs_diff(index))
                });
                active.set(None);
                if let Some(next) = next {
                    self.activate_workspace(next, true);
                }
            }
            Some(current) if current > index => {
                active.set(Some(current - 1));
            }
            _ => {}
        }
        self.save_state();
    }

    pub fn workspace_by_path(&self, path: &str) -> Option<WorkspaceModel> {
        self.workspaces_signal().with_untracked(|list| {
            list.iter()
                .copied()
                .filter(|workspace| workspace.bot_owner.is_none())
                .find(|workspace| workspace.path.with_untracked(|p| p.as_ref() == path))
        })
    }

    /// The hidden home workspace owned by a bot, if it has been created.
    pub(super) fn bot_workspace(&self, bot_id: u64) -> Option<WorkspaceModel> {
        self.workspaces_signal().with_untracked(|list| {
            list.iter()
                .copied()
                .find(|workspace| workspace.bot_owner == Some(bot_id))
        })
    }

    /// Reactive id of the workspace whose settings window is open.
    pub fn workspace_settings_signal(&self) -> Signal<Option<WorkspaceId>> {
        self.inner.with(|i| i.workspace_settings)
    }

    /// Open the standalone workspace settings window for `id`.
    pub fn open_workspace_settings(&self, id: WorkspaceId) {
        self.inner
            .with(|i| i.workspace_settings.set_silent(Some(id)));
    }

    /// Close the standalone workspace settings window.
    pub fn close_workspace_settings(&self) {
        self.inner.with(|i| i.workspace_settings.set_silent(None));
    }

    /// Set a workspace's icon (built-in, local image, or repository avatar)
    /// and persist it.
    pub fn set_workspace_icon(&self, id: WorkspaceId, icon: WorkspaceIcon) {
        let Some(workspace) = self.workspace_by_id(id) else {
            return;
        };
        let thumb = self.build_workspace_thumb(&icon);
        if workspace.icon.with_untracked(|current| current == &icon)
            && workspace
                .icon_thumb
                .with_untracked(|current| current == &thumb)
        {
            return;
        }
        workspace.icon.set(icon);
        workspace.icon_thumb.set(thumb);
        self.save_state();
    }

    pub fn set_workspace_icon_builtin(&self, id: WorkspaceId, icon_id: &str) {
        if !BUILTIN_WORKSPACE_ICONS.contains(&icon_id) {
            return;
        }
        self.set_workspace_icon(id, WorkspaceIcon::BuiltIn(icon_id.to_owned()));
    }

    pub fn clear_workspace_icon(&self, id: WorkspaceId) {
        self.set_workspace_icon(id, WorkspaceIcon::None);
    }

    /// Rename a workspace; an empty or whitespace-only name resets it to the
    /// folder name. Persisted in `state.json`.
    pub fn rename_workspace(&self, id: WorkspaceId, name: Option<String>) {
        let Some(workspace) = self.workspace_by_id(id) else {
            return;
        };
        let next: Option<SharedString> = name
            .map(|name| name.trim().chars().take(80).collect::<String>())
            .filter(|name| !name.is_empty())
            .map(SharedString::from);
        if workspace.name.with_untracked(|current| current == &next) {
            return;
        }
        workspace.name.set(next);
        self.save_state();
    }

    /// Collapse or expand a workspace's session list; persisted in `state.json`.
    pub fn set_workspace_collapsed(&self, id: WorkspaceId, collapsed: bool) {
        let Some(workspace) = self.workspace_by_id(id) else {
            return;
        };
        if workspace.collapsed.get_untracked() == collapsed {
            return;
        }
        workspace.collapsed.set(collapsed);
        self.save_state();
    }

    /// Whether any workspace currently shows its session list (tracked for menus).
    pub fn any_workspace_expanded(&self) -> bool {
        self.workspaces_signal()
            .get()
            .iter()
            .filter(|workspace| workspace.bot_owner.is_none())
            .any(|workspace| !workspace.collapsed.get())
    }

    /// Collapse or expand every workspace's session list; persisted in `state.json`.
    pub fn set_all_workspaces_collapsed(&self, collapsed: bool) {
        self.workspaces_signal().with_untracked(|list| {
            for workspace in list {
                if workspace.bot_owner.is_none() {
                    workspace.collapsed.set(collapsed);
                }
            }
        });
        self.save_state();
    }

    fn build_workspace_thumb(&self, icon: &WorkspaceIcon) -> Option<WorkspaceThumb> {
        let WorkspaceIcon::Image(path) = icon else {
            return None;
        };
        let bytes = std::fs::read(path).ok()?;
        if bytes.is_empty() || bytes.len() > 2 * 1024 * 1024 {
            return None;
        }
        let image = image::load_from_memory(&bytes).ok()?;
        if image.width() > 4096 || image.height() > 4096 {
            return None;
        }
        let side = image.width().min(image.height());
        let x = (image.width() - side) / 2;
        let y = (image.height() - side) / 2;
        let cropped = image::imageops::crop_imm(&image, x, y, side, side).to_image();
        let resized =
            image::imageops::resize(&cropped, 64, 64, image::imageops::FilterType::Lanczos3);
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(resized)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .ok()?;
        use sha2::Digest;
        let hash: String = sha2::Sha256::digest(&png)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let dir = self.workspace_icons_dir().join("thumbs");
        let _ = std::fs::create_dir_all(&dir);
        let thumb_path = dir.join(format!("{hash}.png"));
        if !thumb_path.is_file() && std::fs::write(&thumb_path, &png).is_err() {
            return None;
        }
        Some(WorkspaceThumb {
            hash,
            path: thumb_path.to_string_lossy().into_owned(),
        })
    }

    pub fn workspace_icon_thumbnail(&self, id: WorkspaceId, hash: &str) -> Option<Vec<u8>> {
        let workspace = self.workspace_by_id(id)?;
        if workspace.bot_owner.is_some() {
            return None;
        }
        let thumb = workspace.icon_thumb.get_untracked()?;
        if thumb.hash != hash {
            return None;
        }
        std::fs::read(thumb.path).ok()
    }

    fn workspace_icons_dir(&self) -> PathBuf {
        let dir = self
            .inner
            .with(|i| i.data_dir.clone())
            .map(|dir| dir.join("workspace-icons"))
            .unwrap_or_else(|| {
                std::env::temp_dir()
                    .join(format!("nsh-peno-workspace-icons-{}", std::process::id()))
            });
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    fn store_workspace_icon_bytes(
        &self,
        id: WorkspaceId,
        bytes: &[u8],
        ext: &str,
    ) -> Result<String, String> {
        let dir = self.workspace_icons_dir();
        let target = dir.join(format!("workspace-{id}.{ext}"));
        std::fs::write(&target, bytes).map_err(|error| {
            if crate::i18n::chinese() {
                format!("保存图标失败：{error}")
            } else {
                format!("Couldn't save the icon: {error}")
            }
        })?;
        let target_text = target.to_string_lossy().into_owned();
        // Remove an older image file with another extension.
        if let Some(workspace) = self.workspace_by_id(id) {
            let previous = workspace.icon.with_untracked(|icon| match icon {
                WorkspaceIcon::Image(path) => Some(PathBuf::from(path)),
                _ => None,
            });
            if let Some(previous) = previous
                && previous != target
                && previous.parent() == Some(dir.as_path())
            {
                let _ = std::fs::remove_file(previous);
            }
        }
        Ok(target_text)
    }

    /// Use a local image file as the workspace icon, copying it into the
    /// app's data directory so the icon survives the original being moved.
    pub fn set_workspace_icon_from_file(
        &self,
        id: WorkspaceId,
        source: &Path,
    ) -> Result<(), String> {
        const MAX_BYTES: u64 = 2 * 1024 * 1024;
        let metadata = std::fs::metadata(source).map_err(|error| {
            if crate::i18n::chinese() {
                format!("无法读取图标文件：{error}")
            } else {
                format!("Couldn't read the icon file: {error}")
            }
        })?;
        if !metadata.is_file() {
            return Err(tr(
                "Choose an image file for the workspace icon.",
                "请选择图片文件作为工作区图标。",
            ));
        }
        if metadata.len() == 0 || metadata.len() > MAX_BYTES {
            return Err(tr(
                "Workspace icons must be 2 MB or smaller.",
                "工作区图标不能超过 2 MB。",
            ));
        }
        let ext = source
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let ext = match ext.as_str() {
            "png" => "png",
            "jpg" | "jpeg" => "jpg",
            "webp" => "webp",
            "gif" => "gif",
            _ => {
                return Err(tr(
                    "Use a PNG, JPEG, WebP or GIF image.",
                    "请使用 PNG、JPEG、WebP 或 GIF 图片。",
                ));
            }
        };
        let bytes = std::fs::read(source).map_err(|error| {
            if crate::i18n::chinese() {
                format!("无法读取图标文件：{error}")
            } else {
                format!("Couldn't read the icon file: {error}")
            }
        })?;
        self.set_workspace_icon_from_bytes(id, &bytes, ext)
    }

    /// Save already-validated image bytes as a workspace icon.
    pub fn set_workspace_icon_from_bytes(
        &self,
        id: WorkspaceId,
        bytes: &[u8],
        _ext: &str,
    ) -> Result<(), String> {
        let Some(ext) = workspace_image_extension(bytes) else {
            return Err(tr(
                "Use a valid PNG, JPEG, WebP or GIF image up to 2 MB.",
                "请使用不超过 2 MB 的有效 PNG、JPEG、WebP 或 GIF 图片。",
            )
            .to_owned());
        };
        if bytes.is_empty()
            || bytes.len() > 2 * 1024 * 1024
            || image::load_from_memory(bytes).is_err()
        {
            return Err(tr(
                "Use a valid PNG, JPEG, WebP or GIF image up to 2 MB.",
                "请使用不超过 2 MB 的有效 PNG、JPEG、WebP 或 GIF 图片。",
            )
            .to_owned());
        }
        let saved = self.store_workspace_icon_bytes(id, bytes, ext)?;
        self.set_workspace_icon(id, WorkspaceIcon::Image(saved));
        Ok(())
    }

    /// The GitHub repository owner of a workspace, when its `origin` remote
    /// points at GitHub.
    pub fn workspace_github_owner(&self, id: WorkspaceId) -> Option<String> {
        let workspace = self.workspace_by_id(id)?;
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        git::read_github_owner(&path)
    }

    pub(super) fn schedule_icon_discovery(&self, workspace: WorkspaceModel) {
        if !matches!(workspace.icon.get_untracked(), WorkspaceIcon::None) {
            return;
        }
        let store = *self;
        let id = workspace.id;
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        spawn(async move {
            let proxy = store.proxy_config();
            let owner = blocking(move || git::read_github_owner(&path))
                .await
                .ok()
                .flatten();
            let Some(owner) = owner else {
                return;
            };
            let bytes = blocking(move || fetch_github_avatar(&owner, proxy))
                .await
                .ok()
                .and_then(Result::ok);
            let Some(bytes) = bytes else {
                return;
            };
            let Some(workspace) = store.workspace_by_id(id) else {
                return;
            };
            if !matches!(workspace.icon.get_untracked(), WorkspaceIcon::None) {
                return;
            }
            let _ = store.set_workspace_icon_from_bytes(id, &bytes, "png");
        });
    }

    /// Fetch the repository owner's GitHub avatar for the workspace icon.
    /// Returns `Ok(false)` when the workspace has no GitHub remote.
    pub async fn refresh_workspace_icon_from_github(
        &self,
        id: WorkspaceId,
    ) -> Result<bool, String> {
        let Some(workspace) = self.workspace_by_id(id) else {
            return Err(tr("Workspace not found.", "未找到工作区。").to_owned());
        };
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        let proxy = self.proxy_config();
        let owner = blocking(move || git::read_github_owner(&path))
            .await
            .map_err(|error| format!("blocking task failed: {error}"))?;
        let Some(owner) = owner else {
            return Ok(false);
        };
        let bytes = blocking(move || fetch_github_avatar(&owner, proxy))
            .await
            .map_err(|error| format!("blocking task failed: {error}"))??;
        self.set_workspace_icon_from_bytes(id, &bytes, "png")?;
        Ok(true)
    }

    /// Whether any session in `workspace` is running or waiting for approval.
    pub fn workspace_has_running_agent(&self, workspace: WorkspaceModel) -> bool {
        workspace.sessions.with(|sessions| {
            sessions.iter().any(|entry| {
                entry
                    .model
                    .meta
                    .with(|meta| meta.status != SessionStatus::Idle)
            })
        })
    }

    /// Re-read the active workspace's checkout (window focus regained).
    pub(super) fn refresh_active_git_checkout(&self) {
        if let Some(workspace) = self.active_workspace() {
            self.refresh_git_checkout(workspace);
        }
    }

    /// Re-read `workspace`'s Git checkout and update its signal only on change.
    pub(crate) fn refresh_git_checkout(&self, workspace: WorkspaceModel) {
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        let next = git::read_checkout(&path);
        if workspace.git.with_untracked(|current| current != &next) {
            workspace.git.set(next);
        }
    }

    /// Local branches and working tree conditions for `workspace`.
    pub fn branch_environment(
        &self,
        workspace: WorkspaceModel,
    ) -> Result<BranchEnvironment, String> {
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        git::load_branch_environment(&path)
    }

    /// Switch `workspace` in place on the daemon and refresh its cached
    /// checkout immediately so snapshots carry the new branch without racing
    /// client-initiated refreshes.
    pub fn switch_git_branch(
        &self,
        workspace: WorkspaceModel,
        target: &BranchTarget,
    ) -> Result<(), BranchSwitchError> {
        if self.workspace_has_running_agent(workspace) {
            return Err(BranchSwitchError::Blocked(BranchBlocker::AgentRunning));
        }
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        let result = git::switch_branch(&path, target);
        self.refresh_git_checkout(workspace);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_workspace_ignores_files_and_missing_directories() {
        let dir = crate::test_support::temp_dir("workspace-guard");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("note.txt");
        std::fs::write(&file, b"not a directory").unwrap();
        let missing = dir.join("missing");

        unsafe {
            std::env::set_var("NSH_PENO_NO_STATE", "1");
            std::env::set_var("NSH_CLAUDE_BIN", "/nonexistent-peno-test/claude");
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let local = tokio::task::LocalSet::new();
        local.block_on(&runtime, async {
            let store = Store::new();
            assert!(!store.add_workspace(file));
            assert!(!store.add_workspace(missing));
            assert!(
                store.workspaces_signal().get_untracked().is_empty(),
                "file or missing paths must not become workspaces"
            );

            assert!(store.add_workspace(dir.to_path_buf()));
            assert_eq!(
                store.workspaces_signal().with_untracked(Vec::len),
                1,
                "a real directory still opens as a workspace"
            );
        });

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn add_workspace_does_not_import_external_provider_sessions() {
        let root = crate::test_support::temp_dir("workspace-import");
        let project = root.join("project");
        let codex_home = root.join("codex-home");
        let rollout_dir = codex_home.join("sessions/2026/01/01");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&rollout_dir).unwrap();
        let external_id = "33333333-4444-4555-8666-777777777777";
        let cwd = std::fs::canonicalize(&project)
            .unwrap()
            .to_string_lossy()
            .to_string();
        let rollout = format!(
            r#"{{"type":"session_meta","payload":{{"id":"{external_id}","cwd":{}}}}}"#,
            serde_json::to_string(&cwd).unwrap()
        );
        std::fs::write(
            rollout_dir.join(format!("rollout-2026-01-01T00-00-00-{external_id}.jsonl")),
            rollout,
        )
        .unwrap();

        struct CodexHomeGuard(Option<std::ffi::OsString>);
        impl Drop for CodexHomeGuard {
            fn drop(&mut self) {
                unsafe {
                    match self.0.take() {
                        Some(value) => std::env::set_var("CODEX_HOME", value),
                        None => std::env::remove_var("CODEX_HOME"),
                    }
                }
            }
        }
        let _codex_home = CodexHomeGuard(std::env::var_os("CODEX_HOME"));
        unsafe {
            std::env::set_var("NSH_PENO_NO_STATE", "1");
            std::env::set_var("NSH_CLAUDE_BIN", "/nonexistent-peno-test/claude");
            std::env::set_var("CODEX_HOME", &codex_home);
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let local = tokio::task::LocalSet::new();
        local.block_on(&runtime, async {
            let store = Store::new();
            assert!(store.add_workspace(project.clone()));

            let workspace = store
                .workspaces_signal()
                .with_untracked(|list| list.first().copied())
                .expect("workspace added");
            let entries = workspace.sessions.with_untracked(|list| list.to_vec());
            assert_eq!(entries.len(), 1, "only the fresh draft session is shown");
            let meta = entries[0].model.meta.get_untracked();
            assert!(meta.draft);
            assert_eq!(meta.session_id, None);
        });

        let _ = std::fs::remove_dir_all(&root);
    }
}
