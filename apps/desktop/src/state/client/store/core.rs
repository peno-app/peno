use super::*;

/// Whether this app runs in `nsh test`. Call inside the reactive runtime.
pub(crate) fn under_test_runner() -> bool {
    is_test_engine(data_dir().as_deref(), &std::env::temp_dir())
}

impl Store {
    pub fn new() -> Self {
        // `nsh test` cannot pass an environment to the app, so a test engine
        // without an explicit daemon directory must not reach the user's daemon.
        if std::env::var_os("NSH_PENO_DAEMON_DIR").is_none() && under_test_runner() {
            let isolated =
                std::env::temp_dir().join(format!("peno-test-daemon-{}", std::process::id()));
            return Self::build(isolated, false);
        }
        let daemon_dir = resolve_and_migrate_daemon_dir(
            std::env::var_os("NSH_PENO_DAEMON_DIR"),
            peno_daemon_api::local::state_dir(),
            data_dir(),
        );
        Self::build(daemon_dir, true)
    }

    pub(in crate::state::client) fn build(daemon_dir: PathBuf, connect_daemon: bool) -> Self {
        let owner = Owner::current();
        let clock = signal(Instant::now());
        let update_target = UpdateTarget::discover();
        let update_supported = update_target.is_some();
        let update_access = update_target
            .as_ref()
            .map(UpdateTarget::access)
            .unwrap_or(crate::update::InstallAccess::Writable);
        let current_version = update_target
            .as_ref()
            .map(|target| target.version().to_owned())
            .or_else(|| nsh_core::element::app_info().and_then(|info| info.version));
        crate::state::voice_prefs::capture_system_locale_early();
        let ipc_worker = IpcWorker::new(daemon_dir.clone());
        let theme = crate::state::ui_prefs::load_theme();
        let language = crate::state::ui_prefs::load_language();
        let sidebar_width = crate::state::ui_prefs::load_sidebar_width()
            .map(clamp_sidebar_width)
            .unwrap_or(DEFAULT_SIDEBAR_WIDTH);
        let store = Store {
            owner,
            inner: stored(StoreInner {
                workspaces: signal(Vec::new()),
                active_workspace: signal(None),
                file_index: RefCell::new(HashMap::new()),
                skill_cache: RefCell::new(crate::state::skills::SkillCache::default()),
                skill_revision: signal(0),
                draft_sync_gates: RefCell::new(HashMap::new()),
                agents: signal(Vec::new()),
                installs: provider::ALL_PROVIDERS
                    .iter()
                    .map(|&kind| (kind, install::InstallJob::new()))
                    .collect(),
                settings_open: signal(false),
                settings_tab: signal(SettingsTab::General),
                rename_target: signal(None),
                sidebar_search_focus_request: signal(false),
                workspace_settings: signal(None),
                automations: signal(Vec::new()),
                automation_runs: signal(Vec::new()),
                main_pane: signal(MainPane::Chat),
                quotas: signal(Vec::new()),
                quota_refreshing: signal(false),
                quota_enabled_providers: signal(Vec::new()),
                bots: signal(Vec::new()),
                bots_open: signal(false),
                last_bot: Cell::new(None),
                last_project: Cell::new(None),
                bot_settings: signal(None),
                image_preview: signal(None),
                default_agent: signal(None),
                default_models: signal(HashMap::new()),
                default_permission_modes: signal(HashMap::new()),
                remember_last_used: signal(true),
                agent_launch: signal(HashMap::new()),
                agent_models: signal(HashMap::new()),
                theme: signal(theme),
                language: signal(language),
                voice_control: stored(None),
                voice_language: signal(crate::state::voice_prefs::load()),
                auto_title_summary: signal(false),
                follow_up_behavior: signal(FollowUpBehavior::Queue),
                prevent_sleep: signal(false),
                lan_access: signal(false),
                http_proxy: signal(String::new()),
                http_proxy_bypass: signal(String::new()),
                sidebar_width: signal(sidebar_width),
                clock,
                revision: signal(0),
                daemon_dir,
                update_phase: signal(if update_supported {
                    UpdatePhase::Idle
                } else {
                    UpdatePhase::Unsupported
                }),
                update_info: signal(None),
                update_target,
                update_access: signal(update_access),
                current_version,
                folder_drop_preview: signal(None),
                folder_drop_leave_gen: std::cell::Cell::new(0),
                workspace_drop_notice: signal(None),
                workspace_drop_notice_gen: std::cell::Cell::new(0),
                workspace_open_queue: std::sync::Arc::new(tokio::sync::Mutex::new(())),
                composer_focus_request: signal(None),
                daemon_error: signal(None),
                ipc_worker,
                in_flight_sends: RefCell::new(std::collections::HashSet::new()),
                rpc_seq_next: std::cell::Cell::new(0),
                rpc_seq_applied: std::cell::Cell::new(0),
                subscription_applies: std::cell::Cell::new(0),
            }),
        };
        apply_language(language);
        if theme != ThemePreference::System {
            set_color_scheme(theme.appearance());
        }
        if connect_daemon {
            store.start_subscription();
            if update_supported {
                store.check_updates(true);
            }
        }
        set_interval(Duration::from_secs(1), move || clock.set(Instant::now()));
        store
    }

    fn start_subscription(&self) {
        let dir = self.daemon_dir();
        let (wake_tx, wake_rx) = std::sync::mpsc::channel();
        let control = Arc::new(SubscriptionControl {
            stop: AtomicBool::new(false),
            wake: wake_tx,
            active_stream: Mutex::new(None),
        });
        let (snapshots, mut snap_rx) = SnapshotChannel::new();
        let (error_tx, mut error_rx) = tokio::sync::mpsc::unbounded_channel::<(u64, String)>();
        let thread_control = control.clone();
        if let Err(error) = std::thread::Builder::new()
            .name("peno-daemon-client".to_owned())
            .spawn(move || run_subscription_loop(dir, snapshots, error_tx, thread_control, wake_rx))
        {
            let err_sig = self.daemon_error_signal();
            set_if_changed(
                err_sig,
                Some(format!("cannot start daemon client thread: {error}")),
            );
            return;
        }
        let store = *self;
        self.owner.run(move || {
            drop(spawn(async move {
                let mut latest_seq = 0_u64;
                loop {
                    tokio::select! {
                        changed = snap_rx.changed() => {
                            if changed.is_err() { break; }
                            let snapshot = snap_rx.borrow_and_update().clone();
                            if let Some((seq, snapshot)) = snapshot
                                && seq > latest_seq
                            {
                                latest_seq = seq;
                                store.inner.with(|inner| {
                                    inner
                                        .subscription_applies
                                        .set(inner.subscription_applies.get() + 1)
                                });
                                store.apply_daemon_snapshot(
                                    Arc::try_unwrap(snapshot).unwrap_or_else(|arc| (*arc).clone()),
                                );
                                store.set_daemon_error(None);
                            }
                        }
                        error = error_rx.recv() => {
                            let Some((seq, message)) = error else { break; };
                            if seq > latest_seq {
                                latest_seq = seq;
                                store.set_daemon_error(Some(message));
                            }
                        }
                    }
                }
            }));
            let cleanup_control = control.clone();
            cleanup(move || cleanup_control.stop());
        });
    }

    pub(in crate::state::client) fn set_daemon_error(&self, error: Option<String>) {
        let signal = self.daemon_error_signal();
        if signal.with_untracked(|current| current.as_ref() == error.as_ref()) {
            return;
        }
        signal.set(error);
    }

    pub(in crate::state::client) fn ipc_worker(&self) -> IpcWorker {
        self.inner.with(|inner| inner.ipc_worker.clone())
    }

    pub(in crate::state::client) fn next_rpc_snapshot_guard(
        &self,
        skip_if_subscription_advanced: bool,
    ) -> RpcSnapshotGuard {
        self.inner.with(|inner| {
            let seq = inner.rpc_seq_next.get().wrapping_add(1);
            inner.rpc_seq_next.set(seq);
            RpcSnapshotGuard {
                seq,
                subscription_applies: inner.subscription_applies.get(),
                skip_if_subscription_advanced,
            }
        })
    }

    pub(in crate::state::client) fn apply_rpc_snapshot(
        &self,
        snapshot: DaemonStateSnapshot,
        guard: RpcSnapshotGuard,
    ) {
        let should_apply = self.inner.with(|inner| {
            let can_apply = guard.seq > inner.rpc_seq_applied.get()
                && !(guard.skip_if_subscription_advanced
                    && inner.subscription_applies.get() != guard.subscription_applies);
            if guard.seq > inner.rpc_seq_applied.get() {
                inner.rpc_seq_applied.set(guard.seq);
            }
            can_apply
        });
        if should_apply {
            self.apply_daemon_snapshot(snapshot);
        }
    }

    pub(in crate::state::client) fn apply_rpc_reply(
        &self,
        snapshot: Option<DaemonStateSnapshot>,
        guard: RpcSnapshotGuard,
    ) {
        match snapshot {
            Some(snapshot) => self.apply_rpc_snapshot(snapshot, guard),
            None => self.inner.with(|inner| {
                if guard.seq > inner.rpc_seq_applied.get() {
                    inner.rpc_seq_applied.set(guard.seq);
                }
            }),
        }
    }

    pub(crate) async fn call_method(&self, method: &str, args: Value) -> Result<Value, String> {
        self.flush_all_pending_drafts();
        let guard = self.next_rpc_snapshot_guard(false);
        match self.ipc_worker().call(method, args).await {
            Ok((result, snapshot)) => {
                self.apply_rpc_reply(snapshot, guard);
                self.set_daemon_error(None);
                result
            }
            Err(error) => {
                self.set_daemon_error(Some(error.clone()));
                Err(error)
            }
        }
    }

    pub(in crate::state::client) fn call_method_sync(
        &self,
        method: &str,
        args: Value,
    ) -> Result<Value, String> {
        self.flush_all_pending_drafts();
        // A synchronous reply can be applied before a previously submitted
        // async command (such as an install rescan) resumes on the UI thread.
        let guard = self.next_rpc_snapshot_guard(false);
        let (result, snapshot) = self.ipc_worker().call_sync(method, args)?;
        self.apply_rpc_reply(snapshot, guard);
        self.set_daemon_error(None);
        result
    }

    pub(in crate::state::client) fn call_or_log(&self, method: &str, args: Value) {
        if let Err(error) = self.call_method_sync(method, args) {
            eprintln!("peno-daemon call {method} failed: {error}");
            self.set_daemon_error(Some(error));
        }
    }

    pub(in crate::state::client) fn apply_daemon_snapshot(&self, snapshot: DaemonStateSnapshot) {
        let base = Instant::now();
        // Collect existing session models, keeping their per-session draft and
        // slot expansion signals alive across snapshots.
        let mut existing_sessions: HashMap<SessionId, SessionModel> = HashMap::new();
        let existing_workspaces = self
            .inner
            .with(|inner| inner.workspaces.with_untracked(|list| list.clone()));
        for workspace in &existing_workspaces {
            let sessions = workspace
                .sessions
                .with_untracked(|list| list.iter().map(|entry| entry.model).collect::<Vec<_>>());
            for model in sessions {
                existing_sessions.insert(model.id, model);
            }
        }
        let existing_workspaces_by_id: HashMap<WorkspaceId, WorkspaceModel> = existing_workspaces
            .iter()
            .map(|workspace| (workspace.id, *workspace))
            .collect();

        let mut models: HashMap<SessionId, SessionModel> = HashMap::new();
        for session in snapshot.sessions {
            let DaemonSessionSnapshot {
                id,
                meta,
                items,
                permission,
                attention,
                models: catalog,
                models_loaded,
                permission_modes,
                slash_commands,
                stats,
                effort,
                effort_by_model,
                title_pending,
                active_output,
                queued: _,
                queue,
                queue_paused,
                can_steer,
                steering_id,
                history_loading,
            } = session;
            let meta = convert_meta(meta);
            let converted_permission = permission.map(|pending| PendingPermission {
                request_id: pending.request_id,
                raw_id: pending.raw_id,
                tool_name: pending.tool_name,
                summary: pending.summary,
                input: pending.input,
                tool_use_id: pending.tool_use_id,
                options: pending.options,
                kind: match pending.kind {
                    peno_daemon_api::state::PermissionKind::Approval => PermissionKind::Approval,
                    peno_daemon_api::state::PermissionKind::Question => PermissionKind::Question,
                },
                multi_select: pending.multi_select,
                header: pending.header,
                question_index: pending.question_index,
                question_total: pending.question_total,
            });
            let model = if let Some(existing) = existing_sessions.remove(&id) {
                // Preserve the locally composed draft title for unsent drafts.
                let mut meta = meta;
                let preserve_title = existing.meta.with_untracked(|old| {
                    old.draft
                        && meta.draft
                        && meta.title_source == TitleSource::Default
                        && old.title_source == TitleSource::Default
                        && !existing.draft.with_untracked(ComposerDraft::is_empty)
                });
                if preserve_title {
                    let old = existing.meta.get_untracked();
                    meta.title = old.title;
                    meta.title_source = old.title_source;
                    meta.title_stage = old.title_stage;
                }
                set_if_changed(existing.meta, meta);
                set_if_changed(existing.permission, converted_permission);
                set_if_changed(existing.attention, attention);
                set_if_changed(existing.models, catalog);
                set_if_changed(existing.models_loaded, models_loaded);
                set_if_changed(existing.permission_modes, permission_modes);
                set_if_changed(existing.slash_commands, slash_commands);
                set_if_changed(existing.stats, convert_stats(stats));
                set_if_changed(existing.effort, effort);
                set_if_changed(existing.effort_by_model, effort_by_model);
                set_if_changed(existing.title_pending, title_pending);
                set_if_changed(existing.active_output, active_output);
                set_if_changed(existing.queue, queue);
                set_if_changed(existing.queue_paused, queue_paused);
                set_if_changed(existing.can_steer, can_steer);
                set_if_changed(existing.steering_id, steering_id);
                set_if_changed(existing.history_loading, history_loading);
                existing
            } else {
                self.owner.run(|| SessionModel {
                    id,
                    history_loading: signal(history_loading),
                    meta: signal(meta),
                    items: signal(Vec::new()),
                    permission: signal(converted_permission),
                    attention: signal(attention),
                    models: signal(catalog),
                    models_loaded: signal(models_loaded),
                    permission_modes: signal(permission_modes),
                    draft: signal(ComposerDraft::default()),
                    slash_commands: signal(slash_commands),
                    stats: signal(convert_stats(stats)),
                    effort: signal(effort),
                    effort_by_model: signal(effort_by_model),
                    title_pending: signal(title_pending),
                    active_output: signal(active_output),
                    queue: signal(queue),
                    queue_paused: signal(queue_paused),
                    can_steer: signal(can_steer),
                    steering_id: signal(steering_id),
                })
            };
            reconcile_items(self.owner, model, items, base);
            models.insert(id, model);
        }

        let mut next_workspaces = Vec::with_capacity(snapshot.workspaces.len());
        for workspace in snapshot.workspaces {
            let DaemonWorkspaceSnapshot {
                id,
                path,
                bot_owner,
                sessions,
                active,
                git,
                icon,
                name,
                collapsed,
                last_selection,
            } = workspace;
            let entries = sessions
                .into_iter()
                .filter_map(|session_id| {
                    models.get(&session_id).copied().map(|model| SessionEntry {
                        id: session_id,
                        model,
                    })
                })
                .collect::<Vec<_>>();
            let checkout = git.map(convert_checkout);
            let icon = WorkspaceIcon::from_persisted(icon.as_deref());
            let workspace = if let Some(workspace) = existing_workspaces_by_id.get(&id).copied() {
                set_if_changed(workspace.path, SharedString::from(path));
                set_if_changed(workspace.sessions, entries);
                set_if_changed(workspace.active, active);
                set_if_changed(workspace.git, checkout);
                set_if_changed(workspace.icon, icon);
                set_if_changed(workspace.name, name.map(SharedString::from));
                set_if_changed(workspace.collapsed, collapsed);
                set_if_changed(workspace.last_selection, last_selection);
                workspace
            } else {
                self.owner.run(|| WorkspaceModel {
                    id,
                    path: signal(SharedString::from(path)),
                    bot_owner,
                    sessions: signal(entries),
                    active: signal(active),
                    git: signal(checkout),
                    icon: signal(icon),
                    name: signal(name.map(SharedString::from)),
                    collapsed: signal(collapsed),
                    last_selection: signal(last_selection),
                })
            };
            next_workspaces.push(workspace);
        }
        set_if_changed(self.inner.with(|inner| inner.workspaces), next_workspaces);
        {
            let active = self.inner.with(|inner| inner.active_workspace);
            let candidate = snapshot.active_workspace;
            let valid = candidate.filter(|&index| {
                self.inner
                    .with(|inner| inner.workspaces.with_untracked(|list| index < list.len()))
            });
            set_if_changed(active, valid);
            // Restore the directory only on startup. Reconnects and subsequent
            // snapshots must not take over the user's local navigation.
            if self.revision_signal().get_untracked() == 0
                && let Some(bot) = untracked(|| self.daemon_workspace()).and_then(|ws| ws.bot_owner)
            {
                self.inner.with(|inner| inner.last_bot.set(Some(bot)));
                self.inner.with(|inner| inner.bots_open).set(true);
            }
        }

        let agents = snapshot
            .agents
            .into_iter()
            .map(convert_agent_status)
            .collect();
        set_if_changed(self.inner.with(|inner| inner.agents), agents);
        set_if_changed(
            self.inner.with(|inner| inner.default_agent),
            snapshot.default_agent,
        );
        set_if_changed(
            self.inner.with(|inner| inner.default_models),
            snapshot.default_models.into_iter().collect(),
        );
        set_if_changed(
            self.inner.with(|inner| inner.default_permission_modes),
            snapshot.default_permission_modes.into_iter().collect(),
        );
        set_if_changed(
            self.inner.with(|inner| inner.remember_last_used),
            snapshot.remember_last_used,
        );
        set_if_changed(
            self.inner.with(|inner| inner.agent_launch),
            snapshot.agent_launch.into_iter().collect(),
        );
        let catalogs = snapshot
            .agent_models
            .into_iter()
            .map(|(kind, catalog)| (kind, convert_catalog(catalog)))
            .collect();
        set_if_changed(self.inner.with(|inner| inner.agent_models), catalogs);
        let automations: Vec<Automation> = snapshot
            .automations
            .into_iter()
            .map(convert_serde)
            .collect();
        set_if_changed(self.inner.with(|inner| inner.automations), automations);
        let runs: Vec<AutomationRun> = snapshot
            .automation_runs
            .into_iter()
            .map(convert_serde)
            .collect();
        set_if_changed(self.inner.with(|inner| inner.automation_runs), runs);
        let bots: Vec<Bot> = snapshot.bots.into_iter().map(convert_serde).collect();
        set_if_changed(self.inner.with(|inner| inner.bots), bots);
        set_if_changed(self.inner.with(|inner| inner.quotas), snapshot.quotas);
        set_if_changed(self.quota_refreshing_signal(), snapshot.quota_refreshing);
        let quota_enabled_providers = snapshot
            .quota_enabled_providers
            .iter()
            .filter_map(|name| ProviderKind::from_name(name))
            .collect();
        set_if_changed(
            self.inner.with(|inner| inner.quota_enabled_providers),
            quota_enabled_providers,
        );

        let revision = self.inner.with(|inner| inner.revision);
        revision.update(|value| *value = value.wrapping_add(1));
        set_if_changed(
            self.inner.with(|inner| inner.auto_title_summary),
            snapshot.auto_title_summary,
        );
        set_if_changed(
            self.inner.with(|inner| inner.follow_up_behavior),
            snapshot.follow_up_behavior,
        );
        set_if_changed(
            self.inner.with(|inner| inner.prevent_sleep),
            snapshot.prevent_sleep,
        );
        set_if_changed(
            self.inner.with(|inner| inner.lan_access),
            snapshot.lan_access,
        );
        set_if_changed(
            self.inner.with(|inner| inner.http_proxy),
            snapshot.http_proxy,
        );
        set_if_changed(
            self.inner.with(|inner| inner.http_proxy_bypass),
            snapshot.http_proxy_bypass,
        );
    }

    pub fn daemon_dir(&self) -> PathBuf {
        self.inner.with(|inner| inner.daemon_dir.clone())
    }

    pub fn daemon_error_signal(&self) -> Signal<Option<String>> {
        self.inner.with(|inner| inner.daemon_error)
    }

    pub fn restart_desktop(&self) {
        let daemon_dir = self.daemon_dir();
        let owner = self.owner;
        owner.run(|| {
            spawn(async move {
                let _ = tokio::task::spawn_blocking(move || {
                    peno_daemon_api::local::shutdown_blocking(&daemon_dir);
                })
                .await;
                nsh_core::element::desktop::restart();
            });
        });
    }

    pub fn update_phase_signal(&self) -> Signal<UpdatePhase> {
        self.inner.with(|inner| inner.update_phase)
    }

    pub fn update_info_signal(&self) -> Signal<Option<UpdateInfo>> {
        self.inner.with(|inner| inner.update_info)
    }

    pub fn current_version(&self) -> Option<String> {
        self.inner.with(|inner| inner.current_version.clone())
    }

    pub fn update_access(&self) -> crate::update::InstallAccess {
        self.inner.with(|inner| inner.update_access.get())
    }

    pub fn update_can_install(&self) -> bool {
        self.update_access().is_writable()
    }

    pub fn update_download_url(&self) -> Option<String> {
        self.inner.with(|inner| {
            inner
                .update_target
                .as_ref()
                .and_then(UpdateTarget::download_url)
        })
    }

    /// Re-probes the install location; permissions and mount state can change
    /// while the app is running.
    pub fn refresh_update_access(&self) {
        let access = self.inner.with(|inner| {
            inner
                .update_target
                .as_ref()
                .map(UpdateTarget::access)
                .unwrap_or(crate::update::InstallAccess::Writable)
        });
        let signal = self.inner.with(|inner| inner.update_access);
        if signal.with_untracked(|current| current != &access) {
            signal.set(access);
        }
    }

    pub fn has_running_sessions(&self) -> bool {
        self.workspaces_signal().with(|workspaces| {
            workspaces.iter().any(|workspace| {
                workspace.sessions.with(|sessions| {
                    sessions.iter().any(|entry| {
                        entry
                            .model
                            .meta
                            .with(|meta| meta.status != SessionStatus::Idle)
                    })
                })
            })
        })
    }

    pub fn check_for_updates(&self) {
        self.check_updates(false);
    }

    fn check_updates(&self, quiet: bool) {
        let Some(target) = self.inner.with(|inner| inner.update_target.clone()) else {
            return;
        };
        self.refresh_update_access();
        let phase = self.update_phase_signal();
        if phase.get().is_busy() {
            return;
        }
        let info = self.update_info_signal();
        phase.set(UpdatePhase::Checking);
        let owner = self.owner;
        owner.run(|| {
            spawn(async move {
                let result = tokio::task::spawn_blocking(move || target.check()).await;
                let outcome = match result {
                    Ok(result) => result,
                    Err(error) => Err(format!("update task failed: {error}")),
                };
                match outcome {
                    Ok(Some(available)) => {
                        info.set(Some(available));
                        phase.set(UpdatePhase::Available);
                    }
                    Ok(None) => {
                        info.set(None);
                        phase.set(UpdatePhase::UpToDate);
                    }
                    Err(error) => {
                        if quiet {
                            eprintln!("peno desktop: update check failed: {error}");
                            phase.set(UpdatePhase::Idle);
                        } else {
                            phase.set(UpdatePhase::Failed(error));
                        }
                    }
                }
            });
        });
    }

    pub fn install_update(&self) {
        if self.has_running_sessions() {
            return;
        }
        let phase = self.update_phase_signal();
        if !matches!(phase.get(), UpdatePhase::Available) {
            return;
        }
        let Some(info) = self.update_info_signal().get() else {
            return;
        };
        let Some(target) = self.inner.with(|inner| inner.update_target.clone()) else {
            return;
        };
        self.refresh_update_access();
        if !self.update_can_install() {
            phase.set(UpdatePhase::Failed(
                "the app's location is not writable".to_owned(),
            ));
            return;
        }
        phase.set(UpdatePhase::Downloading {
            received: 0,
            total: info.size,
        });
        let owner = self.owner;
        let daemon_dir = self.daemon_dir();
        owner.run(|| {
            spawn(async move {
                let (sender, mut receiver) =
                    tokio::sync::mpsc::unbounded_channel::<UpdateProgress>();
                let task_target = target.clone();
                let task_info = info.clone();
                let task = tokio::task::spawn_blocking(move || {
                    task_target.install(&task_info, |progress| {
                        let _ = sender.send(progress);
                    })
                });
                while let Some(progress) = receiver.recv().await {
                    match progress {
                        UpdateProgress::Download { received, total } => {
                            phase.set(UpdatePhase::Downloading { received, total });
                        }
                        UpdateProgress::Installing => {
                            phase.set(UpdatePhase::Installing);
                        }
                    }
                }
                let result = match task.await {
                    Ok(result) => result,
                    Err(error) => Err(format!("update task failed: {error}")),
                };
                match result {
                    Ok(()) => {
                        phase.set(UpdatePhase::Restarting);
                        let _ = tokio::task::spawn_blocking(move || {
                            peno_daemon_api::local::shutdown_blocking(&daemon_dir);
                        })
                        .await;
                        nsh_core::element::desktop::restart();
                    }
                    Err(error) => phase.set(UpdatePhase::Failed(error)),
                }
            });
        });
    }

    pub fn revision_signal(&self) -> Signal<u64> {
        self.inner.with(|inner| inner.revision)
    }

    pub fn clock_signal(&self) -> Signal<Instant> {
        self.inner.with(|inner| inner.clock)
    }
}
