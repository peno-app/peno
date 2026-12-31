use super::*;

const CACHE_DEBOUNCE: Duration = Duration::from_millis(800);

fn now_ms() -> u64 {
    chrono::Utc::now().timestamp_millis().max(0) as u64
}

impl Chat {
    fn current_cache_scope(self) -> Option<String> {
        self.devices
            .with(Devices::cache_key)
            .map(|raw| offline_cache::scope_id(&raw))
    }

    pub(in crate::chat) fn restore_offline_directory(self) {
        let token = self.cache_directory_token.get().wrapping_add(1);
        self.cache_directory_token.replace(token);
        self.directory_from_cache.set(false);
        let Some(scope) = self.current_cache_scope() else {
            return;
        };
        self.offline.load_directory(scope, token);
    }

    pub(in crate::chat) fn invalidate_directory_cache_load(self) {
        let token = self.cache_directory_token.get().wrapping_add(1);
        self.cache_directory_token.replace(token);
    }

    pub(in crate::chat) fn accept_cached_directory(
        self,
        scope: String,
        token: u64,
        snapshot: Option<offline_cache::DirectorySnapshot>,
    ) {
        let Some(mut snapshot) = snapshot else {
            return;
        };
        if self.cache_directory_token.get() != token
            || self.current_cache_scope().as_deref() != Some(scope.as_str())
            || !self.workspaces.with_untracked(Vec::is_empty)
            || snapshot.workspaces.is_empty()
            || snapshot.desktop != scope
        {
            return;
        }
        // Cached rows are read-only snapshots; stale running/approval states are misleading offline.
        for workspace in &mut snapshot.workspaces {
            for session in &mut workspace.sessions {
                session.status = Status::Idle;
            }
        }
        let active = snapshot.active_workspace;
        if !self.workspace_state_initialized.replace(true) {
            self.workspace_expanded.set(HashSet::from([active]));
        }
        let name = snapshot
            .workspaces
            .iter()
            .find(|workspace| workspace.id == active)
            .map(|workspace| workspace.name.clone())
            .unwrap_or(snapshot.workspace);
        self.active_workspace.set(active);
        self.workspace.set(name);
        self.agent.set(snapshot.agent);
        self.agents.set(snapshot.agents);
        self.workspaces.set(snapshot.workspaces);
        self.directory_from_cache.set(true);
    }

    pub(in crate::chat) fn restore_session_cache(self, session: u64) {
        let token = self.cache_session_token.get().wrapping_add(1);
        self.cache_session_token.replace(token);
        self.messages_from_cache.set(false);
        let Some(scope) = self.current_cache_scope() else {
            return;
        };
        self.offline.load_session(scope, session, token);
    }

    pub(in crate::chat) fn invalidate_session_cache_load(self) {
        let token = self.cache_session_token.get().wrapping_add(1);
        self.cache_session_token.replace(token);
        self.messages_from_cache.set(false);
    }

    pub(in crate::chat) fn accept_cached_session(
        self,
        scope: String,
        token: u64,
        session: u64,
        snapshot: Option<offline_cache::ConversationSnapshot>,
    ) {
        if self.cache_session_token.get() != token
            || self.current_cache_scope().as_deref() != Some(scope.as_str())
            || self.current.get().map(|s| s.id) != Some(session)
            || self.conversation_route_id() != Some(session)
            || !self.messages.with_untracked(Vec::is_empty)
        {
            return;
        }
        let summary = self
            .workspaces
            .with_untracked(|workspaces| {
                workspaces
                    .iter()
                    .flat_map(|workspace| workspace.sessions.iter())
                    .find(|row| row.id == session)
                    .cloned()
            })
            .map(|mut row| {
                row.status = Status::Idle;
                row
            });
        if let Some(row) = summary {
            self.current.set(Some(row));
        } else {
            self.current.update(|current| {
                if let Some(current) = current
                    && current.id == session
                {
                    current.status = Status::Idle;
                }
            });
        }
        let Some(snapshot) = snapshot.filter(|snapshot| {
            snapshot.desktop == scope
                && snapshot.session == session
                && !snapshot.messages.is_empty()
        }) else {
            return;
        };
        self.messages.set(snapshot.messages);
        self.has_more.set(snapshot.has_more);
        self.truncated.set(snapshot.truncated);
        self.messages_from_cache.set(true);
    }

    fn arm_cache_timer(self) {
        if self.cache_timer.with(|timer| timer.is_some()) {
            return;
        }
        let timer = set_timeout(CACHE_DEBOUNCE, move || {
            self.cache_timer.replace(None);
            self.flush_offline_cache_payloads();
        });
        self.cache_timer.replace(Some(timer));
    }

    pub(in crate::chat) fn schedule_directory_cache_save(self) {
        if self.current_cache_scope().is_none() {
            return;
        }
        self.cache_pending_directory.replace(true);
        self.arm_cache_timer();
    }

    pub(in crate::chat) fn schedule_session_cache_save(self, session: u64) {
        if self.current_cache_scope().is_none() || self.messages_from_cache.get() {
            return;
        }
        self.cache_pending_session.replace(Some(session));
        self.arm_cache_timer();
    }

    pub(in crate::chat) fn flush_offline_cache_writes(self) {
        if let Some(timer) = self.cache_timer.replace(None) {
            timer.cancel();
        }
        self.flush_offline_cache_payloads();
    }

    fn flush_offline_cache_payloads(self) {
        let Some(scope) = self.current_cache_scope() else {
            self.cache_pending_directory.replace(false);
            self.cache_pending_session.replace(None);
            return;
        };
        if self.cache_pending_directory.replace(false) && !self.directory_from_cache.get() {
            let snapshot = offline_cache::DirectorySnapshot {
                schema: 1,
                desktop: scope.clone(),
                saved_at_ms: now_ms(),
                active_workspace: self.active_workspace.get(),
                workspace: self.workspace.get(),
                agent: self.agent.get(),
                agents: self.agents.get(),
                workspaces: self.workspaces.get(),
            };
            self.offline.save_directory(scope.clone(), snapshot);
        }
        if let Some(session) = self.cache_pending_session.replace(None)
            && !self.messages_from_cache.get()
            && self.current.get().map(|s| s.id) == Some(session)
        {
            let snapshot = offline_cache::ConversationSnapshot {
                schema: 1,
                desktop: scope.clone(),
                session,
                saved_at_ms: now_ms(),
                has_more: self.has_more.get(),
                truncated: self.truncated.get(),
                messages: self.messages.get(),
            };
            self.offline.save_session(scope, snapshot);
        }
    }

    fn cancel_offline_cache_writes(self) {
        if let Some(timer) = self.cache_timer.replace(None) {
            timer.cancel();
        }
        self.cache_pending_directory.replace(false);
        self.cache_pending_session.replace(None);
    }

    pub(in crate::chat) fn reset_offline_cache_state(self) {
        self.cancel_offline_cache_writes();
        self.invalidate_directory_cache_load();
        let token = self.cache_session_token.get().wrapping_add(1);
        self.cache_session_token.replace(token);
        self.directory_from_cache.set(false);
        self.messages_from_cache.set(false);
    }

    pub(in crate::chat) fn forget_offline_cache(self) {
        let scope = self.current_cache_scope();
        self.cancel_offline_cache_writes();
        self.invalidate_directory_cache_load();
        let token = self.cache_session_token.get().wrapping_add(1);
        self.cache_session_token.replace(token);
        self.directory_from_cache.set(false);
        self.messages_from_cache.set(false);
        if let Some(scope) = scope {
            self.offline.forget(&scope);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::{CacheLocation, CacheOptions, EngineConfig};
    use nsh_testing::{Headless, MemoryStorage};

    fn saved_devices() -> String {
        serde_json::json!({
            "serial": 1,
            "active": 1,
            "entries": [{
                "id": 1,
                "credentials": {
                    "url": "ws://127.0.0.1:1/v2/ws",
                    "device_id": "mobile_01",
                    "token": "A".repeat(43),
                    "private_key": "A".repeat(43),
                    "public_key": "A".repeat(43),
                    "pairing_id": "pair_01",
                    "peer_id": "host_01",
                    "peer_key": "A".repeat(43),
                    "secret": "A".repeat(43)
                }
            }]
        })
        .to_string()
    }

    fn session() -> Session {
        Session {
            id: 42,
            title: "Cached session".into(),
            agent: "codex".into(),
            agent_id: Some("codex".into()),
            status: Status::Idle,
            writable: true,
            pinned: false,
            draft: false,
            updated_at_ms: Some(123),
            last_message: Some("preview".into()),
        }
    }

    #[component]
    fn CacheWriteFixture() -> impl IntoElement {
        let routes = signal(vec![Route::Home]);
        let chat = Chat::new(routes);
        let seed = move || {
            chat.apply(
                View::Workspaces {
                    active: 7,
                    workspaces: vec![probe::app::Workspace {
                        id: 7,
                        name: "Studio".into(),
                        icon: None,
                        sessions: vec![session()],
                        truncated: false,
                    }],
                    agent: Some("codex".into()),
                    agents: vec![AgentOption {
                        id: "codex".into(),
                        name: "Codex".into(),
                    }],
                    capabilities: Capabilities::default(),
                    more: false,
                },
                false,
            );
            chat.set_conversation_route(Some(42));
            chat.apply(
                View::Conversation {
                    session: session(),
                    messages: vec![Message::User {
                        id: 1,
                        text: "Cached hello".into(),
                        thumbnails: vec![],
                    }],
                    interaction: None,
                    queued: vec![],
                    queue_paused: false,
                    can_steer: false,
                    steering_id: None,
                    steer_interrupts: false,
                    controls: Box::new(empty_controls()),
                    has_more: false,
                    truncated: false,
                    capabilities: Capabilities::default(),
                },
                false,
            );
            chat.flush_offline_cache_writes();
        };
        view()
            .w_full()
            .h_full()
            .test_id("cache-write-fixture")
            .child(
                button()
                    .test_id("seed-cache")
                    .child(text("Seed"))
                    .on_press(seed),
            )
            .child(
                button()
                    .test_id("forget-cache")
                    .child(text("Forget"))
                    .on_press(move || chat.forget_offline_cache()),
            )
    }

    #[test]
    fn chat_flushes_directory_and_session_cache_and_forgets_them() {
        let cache = tempfile::tempdir().unwrap();
        let storage = MemoryStorage::new([("link_v2".to_owned(), saved_devices())]);
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<CacheWriteFixture>());
        config.storage = Some(storage);
        config.cache = CacheOptions::at(CacheLocation::Dir(cache.path().to_path_buf()));
        let mut app = Headless::start(config).unwrap();
        app.wait_for("id:seed-cache").unwrap();
        app.press("id:seed-cache").unwrap();
        let scope = offline_cache::scope_id("1:mobile_01:host_01");
        let desktop = cache
            .path()
            .join("default")
            .join("offline-v1")
            .join("desktops")
            .join(&scope);
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while !(desktop.join("directory.json").exists()
            && desktop.join("sessions").is_dir()
            && std::fs::read_dir(desktop.join("sessions"))
                .is_ok_and(|mut entries| entries.next().is_some()))
        {
            assert!(
                std::time::Instant::now() < deadline,
                "cache files were not written"
            );
            app.wait(Duration::from_millis(20)).unwrap();
        }
        let directory: serde_json::Value =
            serde_json::from_slice(&std::fs::read(desktop.join("directory.json")).unwrap())
                .unwrap();
        assert_eq!(directory["schema"], 1);
        assert_eq!(directory["workspaces"][0]["name"], "Studio");
        let session_file = std::fs::read_dir(desktop.join("sessions"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let conversation: serde_json::Value =
            serde_json::from_slice(&std::fs::read(session_file).unwrap()).unwrap();
        assert_eq!(conversation["session"], 42);
        assert_eq!(conversation["messages"][0]["text"], "Cached hello");

        app.press("id:forget-cache").unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while desktop.exists() {
            assert!(
                std::time::Instant::now() < deadline,
                "forget did not remove the desktop cache"
            );
            app.wait(Duration::from_millis(20)).unwrap();
        }
    }
}
