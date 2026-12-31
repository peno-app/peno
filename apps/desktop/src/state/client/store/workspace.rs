use super::*;

impl Store {
    pub fn workspaces_signal(&self) -> Signal<Vec<WorkspaceModel>> {
        self.inner.with(|inner| inner.workspaces)
    }

    pub fn active_workspace_signal(&self) -> Signal<Option<usize>> {
        self.inner.with(|inner| inner.active_workspace)
    }

    pub fn active_workspace_index_signal(&self) -> Signal<Option<usize>> {
        self.active_workspace_signal()
    }

    pub fn active_workspace_index(&self) -> Option<usize> {
        self.active_workspace_signal().get()
    }

    pub(super) fn daemon_workspace(&self) -> Option<WorkspaceModel> {
        let index = self.active_workspace_index()?;
        self.workspaces_signal()
            .with(|list| list.get(index).copied())
    }

    pub fn active_workspace(&self) -> Option<WorkspaceModel> {
        // An empty directory must not expose the other directory's composer or commands.
        let bots = self.bots_open();
        self.daemon_workspace()
            .filter(|ws| ws.bot_owner.is_some() == bots)
    }

    pub fn active_session(&self) -> Option<SessionModel> {
        let workspace = self.active_workspace()?;
        let active = workspace.active.get();
        workspace
            .sessions
            .with_untracked(|list| {
                list.iter()
                    .find(|entry| Some(entry.id) == active)
                    .map(|entry| entry.model)
            })
            .or_else(|| {
                workspace
                    .sessions
                    .with_untracked(|list| list.first().map(|entry| entry.model))
            })
    }

    pub fn active_session_id(&self) -> Option<String> {
        self.active_session()
            .and_then(|model| model.meta.get().session_id)
    }

    pub fn image_preview_signal(&self) -> Signal<Option<ImagePreview>> {
        self.inner.with(|inner| inner.image_preview)
    }

    pub fn open_image_preview(&self, src: impl Into<String>, alt: impl Into<String>) {
        self.image_preview_signal().set(Some(ImagePreview {
            src: src.into(),
            alt: alt.into(),
        }));
    }

    pub fn close_image_preview(&self) {
        self.image_preview_signal().set(None);
    }

    pub fn clear_workspace_selection(&self, id: WorkspaceId) {
        self.call_or_log("clear_workspace_selection", json!({ "workspace": id }));
    }

    pub fn workspace_by_id(&self, id: WorkspaceId) -> Option<WorkspaceModel> {
        self.workspaces_signal()
            .with_untracked(|list| list.iter().copied().find(|workspace| workspace.id == id))
    }

    pub fn workspace_by_path(&self, path: &str) -> Option<WorkspaceModel> {
        self.workspaces_signal().with_untracked(|list| {
            list.iter()
                .copied()
                .filter(|workspace| workspace.bot_owner.is_none())
                .find(|workspace| workspace.path.with_untracked(|p| p.as_ref() == path))
        })
    }

    pub fn session_cwd(&self, session_id: SessionId) -> Option<PathBuf> {
        self.workspaces_signal().with_untracked(|list| {
            list.iter().find_map(|workspace| {
                workspace
                    .sessions
                    .with_untracked(|sessions| sessions.iter().any(|entry| entry.id == session_id))
                    .then(|| PathBuf::from(workspace.path.get_untracked().as_ref()))
            })
        })
    }

    pub fn open_folder_dialog(&self) {
        let store = *self;
        // Present on the initiating window, but keep the answer alive if the
        // menu or sidebar that launched the picker is rebuilt while it is open.
        let selection = file_dialog()
            .title(tr("Choose Project Folder", "选择项目文件夹"))
            .open_folder();
        self.owner.run(move || {
            spawn(async move {
                match selection.await {
                    Ok(Some(path)) => store.add_workspace(path),
                    Ok(None) => {}
                    Err(error) => {
                        eprintln!("peno desktop: folder picker failed: {error}");
                        store.show_workspace_drop_notice(tr(
                            "Could not open the folder picker. Try dragging a folder into the window.",
                            "无法打开文件夹选择器，请尝试将文件夹拖入窗口。",
                        ));
                    }
                }
            });
        });
    }

    pub(crate) fn folder_drop_preview_signal(&self) -> Signal<Option<FolderDropPreview>> {
        self.inner.with(|inner| inner.folder_drop_preview)
    }

    pub(crate) fn folder_drop_blocked(&self) -> bool {
        self.image_preview_signal().get_untracked().is_some()
            || self.rename_target().get_untracked().is_some()
            || self.workspace_settings_signal().get_untracked().is_some()
            || self.bot_settings_signal().get_untracked().is_some()
    }

    pub(crate) fn set_folder_drop_preview(&self, preview: Option<FolderDropPreview>) {
        self.bump_folder_drop_leave_gen();
        let next = if preview.is_some() && self.folder_drop_blocked() {
            None
        } else {
            preview
        };
        set_if_changed(self.folder_drop_preview_signal(), next);
    }

    pub(crate) fn clear_folder_drop_preview(&self) {
        self.bump_folder_drop_leave_gen();
        let signal = self.folder_drop_preview_signal();
        if signal.get_untracked().is_some() {
            signal.set(None);
        }
    }

    pub(crate) fn schedule_folder_drop_leave(&self) {
        let generation = self.bump_folder_drop_leave_gen();
        let store = *self;
        drop(set_timeout(Duration::from_millis(60), move || {
            if store.folder_drop_leave_gen() == generation {
                store.clear_folder_drop_preview();
            }
        }));
    }

    fn folder_drop_leave_gen(&self) -> u64 {
        self.inner.with(|inner| inner.folder_drop_leave_gen.get())
    }

    fn bump_folder_drop_leave_gen(&self) -> u64 {
        self.inner.with(|inner| {
            let next = inner.folder_drop_leave_gen.get().wrapping_add(1);
            inner.folder_drop_leave_gen.set(next);
            next
        })
    }

    pub(crate) fn workspace_drop_notice_signal(&self) -> Signal<Option<String>> {
        self.inner.with(|inner| inner.workspace_drop_notice)
    }

    pub(crate) fn show_workspace_drop_notice(&self, message: String) {
        let generation = self.bump_workspace_drop_notice_gen();
        self.workspace_drop_notice_signal().set(Some(message));
        let store = *self;
        drop(set_timeout(Duration::from_secs(4), move || {
            if store.workspace_drop_notice_gen() == generation {
                store.dismiss_workspace_drop_notice();
            }
        }));
    }

    pub(crate) fn dismiss_workspace_drop_notice(&self) {
        self.bump_workspace_drop_notice_gen();
        let signal = self.workspace_drop_notice_signal();
        if signal.get_untracked().is_some() {
            signal.set(None);
        }
    }

    fn workspace_drop_notice_gen(&self) -> u64 {
        self.inner
            .with(|inner| inner.workspace_drop_notice_gen.get())
    }

    fn bump_workspace_drop_notice_gen(&self) -> u64 {
        self.inner.with(|inner| {
            let next = inner.workspace_drop_notice_gen.get().wrapping_add(1);
            inner.workspace_drop_notice_gen.set(next);
            next
        })
    }

    pub(crate) fn composer_focus_request_signal(&self) -> Signal<Option<(u64, u32)>> {
        self.inner.with(|inner| inner.composer_focus_request)
    }

    pub(crate) fn request_composer_focus(&self, caret: u32) {
        self.composer_focus_request_signal().update(|request| {
            let next_gen = request
                .map(|(generation, _)| generation)
                .unwrap_or(0)
                .wrapping_add(1);
            *request = Some((next_gen, caret));
        });
    }

    /// Folder picks and drops share one ordered queue and the same feedback.
    pub fn add_workspace(&self, path: PathBuf) {
        let store = *self;
        let queue = self.inner.with(|inner| inner.workspace_open_queue.clone());
        self.owner.run(move || {
            spawn(async move {
                let _guard = queue.lock().await;
                // The subscription may deliver the new workspace before the call returns.
                let previous = store.workspaces_signal().get_untracked();
                let result = store
                    .call_method("add_workspace", json!({ "path": path.to_string_lossy() }))
                    .await;
                batch(|| {
                    match result {
                        Ok(Value::Bool(true)) => {
                            store.show_directory(false);
                            if store.active_workspace().is_some_and(|ws| previous.contains(&ws)) {
                                store.show_workspace_drop_notice(tr(
                                    "Workspace already open. Switched to it.",
                                    "工作区已打开，已切换到该工作区。",
                                ));
                            } else {
                                store.dismiss_workspace_drop_notice();
                            }
                        }
                        Ok(_) => store.show_workspace_drop_notice(tr(
                            "Could not open folder.",
                            "无法打开文件夹。",
                        )),
                        Err(error) => {
                            eprintln!("peno-daemon call add_workspace failed: {error}");
                            store.show_workspace_drop_notice(tr(
                                "Could not open folder. Check that the Peno service is running and try again.",
                                "无法打开文件夹。请确认 Peno 后台服务正在运行后重试。",
                            ));
                        }
                    }
                });
            });
        });
    }

    pub fn rename_workspace(&self, id: WorkspaceId, name: Option<String>) {
        self.call_or_log("rename_workspace", json!({ "workspace": id, "name": name }));
    }

    pub fn remove_workspace(&self, id: WorkspaceId) {
        if self.workspace_settings_signal().get_untracked() == Some(id) {
            self.close_workspace_settings();
        }
        self.call_or_log("remove_workspace", json!({ "workspace": id }));
    }

    pub fn confirm_remove_workspace(&self, workspace: WorkspaceModel) {
        let name = workspace
            .name
            .with_untracked(|name| name.as_ref().map(|name| name.to_string()))
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| {
                let path = workspace.path.get_untracked();
                Path::new(path.as_ref())
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string())
            });
        let store = *self;
        spawn(async move {
            let answer = nsh_core::element::dialog(AlertDialogRequest {
                id: 0,
                title: Some(tr("Delete workspace?", "删除工作区？")),
                message: Some(if crate::i18n::chinese() {
                    format!("“{name}”将从侧边栏移除，磁盘上的文件夹不会被删除。")
                } else {
                    format!(
                        "“{name}” will be removed from the sidebar. The folder on disk is not deleted."
                    )
                }),
                buttons: vec![
                    DialogButton {
                        text: tr("Cancel", "取消"),
                        style: DialogButtonStyle::Cancel,
                    },
                    DialogButton {
                        text: tr("Delete", "删除"),
                        style: DialogButtonStyle::Destructive,
                    },
                ],
                cancelable: true,
                sheet: false,
                input: None,
            })
            .await;
            if answer.index == 1 {
                store.remove_workspace(workspace.id);
            }
        });
    }

    pub fn set_workspace_collapsed(&self, id: WorkspaceId, collapsed: bool) {
        self.call_or_log(
            "set_workspace_collapsed",
            json!({ "workspace": id, "collapsed": collapsed }),
        );
    }

    pub fn set_all_workspaces_collapsed(&self, collapsed: bool) {
        self.call_or_log(
            "set_all_workspaces_collapsed",
            json!({ "collapsed": collapsed }),
        );
    }

    pub fn any_workspace_expanded(&self) -> bool {
        self.workspaces_signal()
            .get()
            .iter()
            .filter(|workspace| workspace.bot_owner.is_none())
            .any(|workspace| !workspace.collapsed.get())
    }

    pub fn set_workspace_icon_builtin(&self, id: WorkspaceId, icon_id: &str) {
        self.call_or_log(
            "set_workspace_icon_builtin",
            json!({ "workspace": id, "icon": icon_id }),
        );
    }

    pub async fn set_workspace_icon_from_file(
        &self,
        id: WorkspaceId,
        source: &Path,
    ) -> Result<(), String> {
        self.call_method(
            "set_workspace_icon_from_file",
            json!({ "workspace": id, "path": source.to_string_lossy() }),
        )
        .await
        .map(|_| ())
    }

    pub fn clear_workspace_icon(&self, id: WorkspaceId) {
        self.call_or_log("clear_workspace_icon", json!({ "workspace": id }));
    }

    pub fn refresh_git_checkout(&self, workspace: WorkspaceModel) {
        self.call_or_log("refresh_git_checkout", json!({ "workspace": workspace.id }));
    }

    pub fn workspace_github_owner(&self, id: WorkspaceId) -> Option<String> {
        let workspace = self.workspace_by_id(id)?;
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        crate::state::git::read_github_owner(&path)
    }

    pub async fn refresh_workspace_icon_from_github(
        &self,
        id: WorkspaceId,
    ) -> Result<bool, String> {
        self.call_method(
            "refresh_workspace_icon_from_github",
            json!({ "workspace": id }),
        )
        .await
        .map(|value| value.as_bool().unwrap_or(false))
    }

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

    pub fn workspace_files(&self, workspace: WorkspaceModel) -> Vec<String> {
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        if let Some(files) = self
            .inner
            .with(|inner| inner.file_index.borrow().get(&path).cloned())
        {
            return files;
        }
        let files = composer::collect_workspace_files(&path, composer::workspace_file_limit());
        self.inner.with(|inner| {
            inner.file_index.borrow_mut().insert(path, files.clone());
        });
        files
    }

    pub fn search_workspace_files(&self, workspace: WorkspaceModel, query: &str) -> Vec<String> {
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        let indexed = self
            .inner
            .with(|inner| inner.file_index.borrow().contains_key(&path));
        if !indexed {
            let files = composer::collect_workspace_files(&path, composer::workspace_file_limit());
            self.inner.with(|inner| {
                inner.file_index.borrow_mut().insert(path.clone(), files);
            });
        }
        self.inner.with(|inner| {
            inner
                .file_index
                .borrow()
                .get(&path)
                .map(|files| composer::mention_candidates(files, query))
                .unwrap_or_default()
        })
    }

    pub fn agent_skills(
        &self,
        workspace: WorkspaceModel,
        kind: ProviderKind,
    ) -> Vec<crate::state::skills::AgentSkill> {
        self.agent_skills_impl(workspace, kind, true)
    }

    pub fn agent_skills_snapshot(
        &self,
        workspace: WorkspaceModel,
        kind: ProviderKind,
    ) -> Vec<crate::state::skills::AgentSkill> {
        self.agent_skills_impl(workspace, kind, false)
    }

    fn agent_skills_impl(
        &self,
        workspace: WorkspaceModel,
        kind: ProviderKind,
        subscribe: bool,
    ) -> Vec<crate::state::skills::AgentSkill> {
        if subscribe {
            let _ = self.inner.with(|inner| inner.skill_revision).get();
        }
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        let (cached, fresh) = self.inner.with(|inner| {
            let cache = inner.skill_cache.borrow();
            (
                cache.cached(&path, kind),
                cache.fresh(&path, kind, Duration::from_secs(5)).is_some(),
            )
        });
        if !fresh {
            self.spawn_agent_skills_fetch(workspace.id, path, kind);
        }
        cached.unwrap_or_default()
    }

    fn spawn_agent_skills_fetch(
        &self,
        workspace_id: WorkspaceId,
        path: PathBuf,
        kind: ProviderKind,
    ) {
        let started = self
            .inner
            .with(|inner| inner.skill_cache.borrow_mut().begin_fetch(&path, kind));
        if !started {
            return;
        }
        let store = *self;
        self.owner.run(move || {
            drop(spawn(async move {
                let result = store
                    .call_method(
                        "agent_skills",
                        json!({ "workspace": workspace_id, "provider": kind }),
                    )
                    .await
                    .and_then(crate::state::skills::parse_agent_skills_value);
                match result {
                    Ok(skills) => {
                        let revision = store.inner.with(|inner| {
                            inner
                                .skill_cache
                                .borrow_mut()
                                .finish_fetch(&path, kind, skills);
                            inner.skill_revision
                        });
                        revision.update(|value| *value = value.wrapping_add(1));
                    }
                    Err(error) => {
                        eprintln!("peno-daemon call agent_skills failed: {error}");
                        store.inner.with(|inner| {
                            inner.skill_cache.borrow_mut().fail_fetch(&path, kind);
                        });
                    }
                }
            }));
        });
    }

    pub(super) fn show_directory(&self, bots: bool) {
        // The directory binding reads the store synchronously when these signals change.
        batch(|| {
            self.inner.with(|inner| inner.bots_open).set(bots);
            self.main_pane_signal().set(MainPane::Chat);
        });
    }

    pub(crate) fn bots_open(&self) -> bool {
        self.inner.with(|inner| inner.bots_open.get())
    }

    pub(crate) fn open_sessions(&self) {
        self.show_directory(false);
        if self
            .daemon_workspace()
            .is_some_and(|ws| ws.bot_owner.is_some())
        {
            let last = self.inner.with(|inner| inner.last_project.get());
            let project = self.workspaces_signal().with_untracked(|list| {
                list.iter()
                    .filter(|ws| ws.bot_owner.is_none())
                    .max_by_key(|ws| Some(ws.id) == last)
                    .copied()
            });
            if let Some(ws) = project {
                if let Some(id) = ws.active.get_untracked() {
                    self.select_in_workspace(ws, id);
                } else {
                    self.new_session_in_workspace(ws);
                }
            }
        }
    }

    pub(crate) fn open_bots(&self) {
        self.show_directory(true);
        if let Some(ws) = self.daemon_workspace() {
            if ws.bot_owner.is_some() {
                return;
            }
            self.inner.with(|inner| inner.last_project.set(Some(ws.id)));
        }
        let last = self.inner.with(|inner| inner.last_bot.get());
        if let Some(id) = last.filter(|&id| self.bot(id).is_some()) {
            let store = *self;
            self.owner.run(move || {
                spawn(async move {
                    store.open_bot(id).await;
                });
            });
        }
    }
}
