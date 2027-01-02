use super::*;
use nsh_engine::EngineConfig;
use nsh_testing::Headless;
use std::panic::{AssertUnwindSafe, catch_unwind};

// Bump together with view_reset_fields! when adding resettable view state.
const EXPECTED_VIEW_RESET_FIELD_COUNT: usize = 44;

static RESET_TEST_OUTCOME: std::sync::Mutex<Option<Result<(), String>>> =
    std::sync::Mutex::new(None);

fn dirty_session() -> Session {
    Session {
        id: 70,
        title: "Dirty session".into(),
        agent: "Claude".into(),
        agent_id: Some("claude".into()),
        status: Status::Running,
        writable: true,
        pinned: true,
        draft: false,
        updated_at_ms: Some(1234),
        last_message: Some("dirty preview".into()),
    }
}

fn dirty_attachment() -> DraftAttachment {
    DraftAttachment {
        meta: probe::app::AttachmentMeta {
            id: 9,
            name: "dirty.png".into(),
            mime: "image/png".into(),
            size: 4,
            sha256: "ab".repeat(32),
        },
        data: nsh_core::ImageData::new(vec![1, 2, 3, 4]),
        preview: None,
    }
}

fn populate_dirty_view_state(chat: Chat) {
    chat.pending_open.replace(Some((3, 70)));
    chat.opening_new.replace(true);
    chat.refresh.replace(true);
    chat.quotas.set(vec![probe::app::ProviderQuota {
        provider: "claude".into(),
        account: None,
        plan: None,
        status: probe::app::QuotaStatus::default(),
        windows: Vec::new(),
        error: None,
        updated_at_ms: None,
        retry_after_ms: None,
    }]);
    chat.pending_usage.set(vec!["claude".into()]);
    chat.usage_sheet.set(Some("claude".into()));
    chat.relay_push.set(Some(true));
    chat.registered.set(true);
    chat.query.set(Some("filter".into()));
    chat.workspace_state_initialized.replace(true);
    chat.workspace_expanded.set(HashSet::from([3]));
    chat.workspace_settings.set(Some(3));
    chat.new_session_workspace.set(Some(3));
    chat.options_page.set(OptionsPage::Workspace);
    chat.preserve_draft_on_open.replace(true);

    // Also covered by reset_index() and set_conversation_route(None).
    chat.workspace_target.replace(Some((3, 70)));
    chat.workspaces.set(vec![probe::app::Workspace {
        id: 3,
        name: "Dirty folder".into(),
        icon: None,
        sessions: Vec::new(),
        truncated: true,
    }]);
    chat.opening_disclosure.set(true);
    chat.active_workspace.set(3);
    chat.workspace.set("dirty-workspace".into());
    chat.agent.set(Some("claude".into()));
    chat.agents.set(vec![AgentOption {
        id: "claude".into(),
        name: "Claude".into(),
    }]);
    chat.skills.set(skills::Catalog {
        items: vec![probe::app::SlashOption {
            token: "/ship".into(),
            description: "Ship".into(),
            group: probe::app::SlashGroup::Skill,
            local: false,
        }],
        complete: true,
    });
    chat.routes.set(vec![Route::Home, Route::Conversation(70)]);

    chat.current.set(Some(dirty_session()));
    chat.messages.set(vec![Message::User {
        id: 70,
        text: "dirty message".into(),
        thumbnails: Vec::new(),
    }]);
    chat.directory_from_cache.set(true);
    chat.messages_from_cache.set(true);
    chat.expanded.set(rows::Disclosures {
        steps: HashMap::from([(70, true)]),
        groups: HashMap::from([(70, true)]),
    });
    chat.interaction.set(Some(Interaction::Approval {
        request_id: "req-1".into(),
        tool: "Bash".into(),
        summary: "run".into(),
    }));
    chat.capabilities.set(Capabilities {
        stop: true,
        approvals: true,
        allow_always: true,
        queue: true,
        queue_actions: true,
        controls: true,
        manage: true,
        attachments: true,
        skills: true,
        quotas: true,
        latency: true,
        device_name: true,
    });
    chat.has_more.set(true);
    chat.loading_older.set(true);
    chat.truncated.set(true);
    chat.queued.set(vec![QueuedPrompt {
        id: 11,
        text: "queued prompt".into(),
        attachment_count: 0,
    }]);
    chat.queue_paused.set(true);
    chat.can_steer.set(true);
    chat.steering_id.set(Some(12));
    chat.steer_interrupts.set(true);
    chat.controls.set(SessionControls {
        allow_default_effort: true,
        permission_mode: "bypassPermissions".into(),
        ..empty_controls()
    });
    chat.sheet_open.set(true);
    chat.attach_sheet_open.set(true);
    chat.pending_pick.replace(Some(PendingPick {
        photos: true,
        session: 70,
        remaining: 2,
        desktop: Some("desktop-1".into()),
    }));
    chat.picking.set(true);
    chat.composer_height.set(px(120.));
    chat.follow_animated.set(true);
    chat.draft.set("dirty draft".into());
    chat.picked_skill.set(Some("ship".into()));
    chat.drafts
        .replace(HashMap::from([(70, "dirty saved draft".to_owned())]));
    chat.attachments.set(vec![dirty_attachment()]);
    chat.file_drafts
        .replace(HashMap::from([(70, vec![dirty_attachment()])]));
    chat.upload.set(Some(1));
}

#[test]
fn reset_view_restores_declared_view_defaults() {
    #[component]
    fn ResetViewHarness() -> impl IntoElement {
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let chat = Chat::new(signal(vec![Route::Home]));
            populate_dirty_view_state(chat);

            // Precondition: every table field actually holds a non-default value.
            assert_eq!(chat.draft.get_untracked(), "dirty draft");
            assert_eq!(chat.quotas.get_untracked().len(), 1);
            assert!(!chat.pending_usage.get_untracked().is_empty());
            assert!(chat.opening_disclosure.get_untracked());
            assert_eq!(chat.usage_sheet.get_untracked(), Some("claude".into()));
            assert_eq!(chat.relay_push.get_untracked(), Some(true));
            assert!(chat.registered.get_untracked());
            assert_eq!(chat.query.get_untracked(), Some("filter".into()));
            assert!(chat.workspace_state_initialized.get());
            assert!(chat.workspace_expanded.get_untracked().contains(&3));
            assert_eq!(chat.workspace_settings.get_untracked(), Some(3));
            assert_eq!(chat.new_session_workspace.get_untracked(), Some(3));
            assert_eq!(chat.options_page.get_untracked(), OptionsPage::Workspace);
            assert!(chat.preserve_draft_on_open.get());
            assert!(chat.pending_open.get().is_some());
            assert!(chat.opening_new.get());
            assert!(chat.refresh.get());
            assert!(chat.current.get_untracked().is_some());
            assert_eq!(chat.messages.get_untracked().len(), 1);
            assert!(chat.directory_from_cache.get_untracked());
            assert!(chat.messages_from_cache.get_untracked());
            assert!(chat.expanded.get_untracked() != rows::Disclosures::default());
            assert!(chat.interaction.get_untracked().is_some());
            assert_ne!(chat.capabilities.get_untracked(), Capabilities::default());
            assert!(chat.has_more.get_untracked() && chat.loading_older.get_untracked());
            assert!(chat.truncated.get_untracked());
            assert_eq!(chat.queued.get_untracked().len(), 1);
            assert!(chat.queue_paused.get_untracked());
            assert!(chat.can_steer.get_untracked());
            assert_eq!(chat.steering_id.get_untracked(), Some(12));
            assert!(chat.steer_interrupts.get_untracked());
            assert_ne!(chat.controls.get_untracked(), empty_controls());
            assert!(chat.sheet_open.get_untracked() && chat.attach_sheet_open.get_untracked());
            assert!(chat.pending_pick.with(|pick| pick.is_some()));
            assert!(chat.picking.get_untracked());
            assert_eq!(chat.composer_height.get_untracked().0, 120.);
            assert!(chat.follow_animated.get_untracked());
            assert_eq!(chat.picked_skill.get_untracked(), Some("ship".into()));
            assert!(!chat.drafts.get().is_empty());
            assert_eq!(chat.attachments.get_untracked().len(), 1);
            assert!(!chat.file_drafts.get().is_empty());
            assert_eq!(chat.upload.get_untracked(), Some(1));

            chat.reset_view();
            assert_reset_defaults(chat);
        }));
        let message = match outcome {
            Ok(()) => None,
            Err(payload) => Some(if let Some(s) = payload.downcast_ref::<String>() {
                s.clone()
            } else if let Some(s) = payload.downcast_ref::<&str>() {
                (*s).to_owned()
            } else {
                "unknown panic in reset_view check".to_owned()
            }),
        };
        *RESET_TEST_OUTCOME.lock().unwrap() = Some(match message {
            Some(msg) => Err(msg),
            None => Ok(()),
        });
        view().w_full().h_full().test_id("reset-view-harness")
    }

    fn assert_reset_defaults(chat: Chat) {
        // Literal expected values, written independently of the macro table so a
        // wrong reset expression or a missing reset assignment fails here.
        assert_eq!(chat.quotas.get_untracked(), Vec::new());
        assert!(!chat.opening_disclosure.get_untracked());
        assert_eq!(chat.usage_sheet.get_untracked(), None);
        assert_eq!(chat.relay_push.get_untracked(), None);
        assert!(!chat.registered.get_untracked());
        assert_eq!(chat.query.get_untracked(), None);
        assert!(!chat.workspace_state_initialized.get());
        assert!(chat.workspace_expanded.get_untracked().is_empty());
        assert_eq!(chat.workspace_settings.get_untracked(), None);
        assert_eq!(chat.new_session_workspace.get_untracked(), None);
        assert_eq!(chat.options_page.get_untracked(), OptionsPage::Home);
        assert!(!chat.preserve_draft_on_open.get());
        assert_eq!(chat.current.get_untracked(), None);
        assert!(chat.messages.get_untracked().is_empty());
        assert!(!chat.directory_from_cache.get_untracked());
        assert!(!chat.messages_from_cache.get_untracked());
        assert!(chat.expanded.get_untracked() == rows::Disclosures::default());
        assert_eq!(chat.interaction.get_untracked(), None);
        assert_eq!(chat.capabilities.get_untracked(), Capabilities::default());
        assert!(!chat.has_more.get_untracked());
        assert!(!chat.loading_older.get_untracked());
        assert!(!chat.truncated.get_untracked());
        assert!(chat.queued.get_untracked().is_empty());
        assert!(!chat.queue_paused.get_untracked());
        assert!(!chat.can_steer.get_untracked());
        assert_eq!(chat.steering_id.get_untracked(), None);
        assert!(!chat.steer_interrupts.get_untracked());
        assert_eq!(chat.controls.get_untracked(), empty_controls());
        assert!(!chat.sheet_open.get_untracked());
        assert!(!chat.attach_sheet_open.get_untracked());
        assert_eq!(chat.pending_open.get(), None);
        assert!(!chat.opening_new.get());
        assert!(!chat.refresh.get());
        assert!(chat.pending_pick.with(|pick| pick.is_none()));
        assert!(!chat.picking.get_untracked());
        assert_eq!(chat.composer_height.get_untracked().0, 44.);
        assert!(!chat.follow_animated.get_untracked());
        assert_eq!(chat.draft.get_untracked(), "");
        assert_eq!(chat.picked_skill.get_untracked(), None);
        assert!(chat.drafts.get().is_empty());
        assert!(chat.attachments.get_untracked().is_empty());
        assert!(chat.file_drafts.get().is_empty());
        assert_eq!(chat.upload.get_untracked(), None);

        // Delegated resets (reset_index and set_conversation_route).
        assert_eq!(chat.workspace_target.get(), None);
        assert!(chat.workspaces.get_untracked().is_empty());
        assert!(chat.pending_usage.get_untracked().is_empty());
        assert_eq!(chat.active_workspace.get_untracked(), 0);
        assert_eq!(chat.workspace.get_untracked(), "");
        assert_eq!(chat.agent.get_untracked(), None);
        assert!(chat.agents.get_untracked().is_empty());
        assert!(chat.skills.get_untracked() == skills::Catalog::default());
        assert!(
            chat.routes
                .with_untracked(|r| matches!(r.as_slice(), [Route::Home]))
        );

        // Registry checks: table matches the exact reviewed field list and count.
        const EXPECTED_TABLE_FIELDS: &[&str] = &[
            "quotas",
            "usage_sheet",
            "relay_push",
            "registered",
            "query",
            "workspace_state_initialized",
            "workspace_expanded",
            "workspace_settings",
            "new_session_workspace",
            "options_page",
            "preserve_draft_on_open",
            "current",
            "messages",
            "directory_from_cache",
            "messages_from_cache",
            "expanded",
            "interaction",
            "capabilities",
            "has_more",
            "loading_older",
            "truncated",
            "queued",
            "queue_paused",
            "can_steer",
            "steering_id",
            "steer_interrupts",
            "controls",
            "sheet_open",
            "header_menu_open",
            "attach_sheet_open",
            "pending_open",
            "opening_new",
            "refresh",
            "pending_pick",
            "picking",
            "composer_height",
            "opening_disclosure",
            "follow_animated",
            "draft",
            "picked_skill",
            "drafts",
            "attachments",
            "file_drafts",
            "upload",
        ];
        assert_eq!(EXPECTED_TABLE_FIELDS.len(), EXPECTED_VIEW_RESET_FIELD_COUNT);
        assert_eq!(
            Chat::VIEW_RESET_FIELD_NAMES.len(),
            EXPECTED_VIEW_RESET_FIELD_COUNT
        );
        assert_eq!(Chat::VIEW_RESET_FIELD_NAMES, EXPECTED_TABLE_FIELDS);
    }

    *RESET_TEST_OUTCOME.lock().unwrap() = None;
    let mut app = Headless::start(EngineConfig::new(nsh_testing::windowed_root::<
        ResetViewHarness,
    >()))
    .expect("start headless reset harness");
    let waited = app.wait_for("id:reset-view-harness");
    let outcome = RESET_TEST_OUTCOME
        .lock()
        .unwrap()
        .take()
        .expect("reset check executed");
    if let Err(message) = outcome {
        panic!("reset_view check failed: {message}");
    }
    waited.expect("reset harness mounted");
}
