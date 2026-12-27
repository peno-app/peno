use super::*;
use nsh_core::platform::{Idiom, Locale, Os};
use nsh_engine::{ColorScheme, EngineConfig};
use nsh_testing::Headless;

fn thought(id: u64, text: &str) -> Message {
    Message::Thinking {
        id,
        text: text.into(),
        streaming: false,
        duration_ms: None,
    }
}

fn tool(id: u64, status: ToolStatus) -> Message {
    Message::Tool {
        id,
        name: "Bash".into(),
        summary: "ls -la".into(),
        status,
        output: Some("hidden output".into()),
    }
}

fn group() -> Vec<Message> {
    vec![
        thought(7, "first thought"),
        tool(8, ToolStatus::Done),
        thought(9, "last thought"),
    ]
}

#[test]
fn only_adjacent_steps_group_and_prose_keeps_its_scroll_target() {
    let mut items = group();
    items.extend([
        Message::Assistant {
            id: 10,
            text: "answer".into(),
            streaming: false,
        },
        thought(11, "single"),
        Message::Notice {
            id: 12,
            text: "notice".into(),
            tone: NoticeTone::Info,
        },
        tool(13, ToolStatus::Failed),
        Message::User {
            id: 14,
            text: "upload".into(),
            thumbnails: vec![],
        },
        thought(15, "next"),
        thought(16, "next again"),
    ]);
    let rows = project(&items);
    assert_eq!(
        rows.iter().map(|r| r.id).collect::<Vec<_>>(),
        [7, 10, 11, 12, 13, 14, 15]
    );
    assert_eq!(rows[5].start, 7);
    assert_eq!(rows[6].end, 10);
    assert_eq!(project(&items[..1]).len(), 1);
    assert!(project(&[]).is_empty());
}

#[component]
fn Fixture() -> impl IntoElement {
    let chat = Chat::new(signal(vec![Route::Home]));
    chat.phase.set(Phase::Online);
    chat.current.set(Some(Session {
        id: 3,
        title: "Example".into(),
        agent: "Fake".into(),
        agent_id: None,
        last_message: None,
        status: Status::Idle,
        writable: true,
        pinned: false,
        updated_at_ms: None,
    }));
    chat.messages.set(group());
    let change = move |id, status| {
        button().test_id(id).child(text(id)).on_press(move || {
            chat.messages.update(|items| items[1] = tool(8, status));
        })
    };
    view()
        .flex_1()
        .child(chat.conversation())
        .child(
            button()
                .test_id("turn-live")
                .child(text("turn-live"))
                .on_press(move || {
                    chat.current.update(|current| {
                        if let Some(session) = current {
                            session.status = Status::Running;
                        }
                    });
                }),
        )
        .child(change("run", ToolStatus::Running))
        .child(change("approval", ToolStatus::AwaitingPermission))
        .child(change("done", ToolStatus::Done))
        .child(change("fail", ToolStatus::Failed))
        .child(
            button()
                .test_id("delta")
                .child(text("Delta"))
                .on_press(move || {
                    chat.messages.update(|items| {
                        if let Some(Message::Thinking { text, .. }) = items.last_mut() {
                            text.push_str(" updated");
                        }
                    });
                }),
        )
        .child(
            button()
                .test_id("stream")
                .child(text("Stream"))
                .on_press(move || {
                    chat.messages.update(|items| {
                        items.push(Message::Thinking {
                            id: 10,
                            text: "new thought".into(),
                            streaming: true,
                            duration_ms: None,
                        })
                    });
                }),
        )
        .child(
            button()
                .test_id("history")
                .child(text("History"))
                .on_press(move || {
                    chat.apply(
                        View::History {
                            session: 3,
                            messages: vec![Message::User {
                                id: 1,
                                text: "earlier prompt".into(),
                                thumbnails: vec![],
                            }],
                            has_more: false,
                            truncated: false,
                        },
                        false,
                    );
                }),
        )
}

fn start() -> Headless {
    Headless::start(EngineConfig::new(nsh_testing::windowed_root::<Fixture>())).unwrap()
}

#[test]
fn process_chevron_follows_the_summary_not_the_screen_edge() -> Result<(), String> {
    let mut app = start();
    app.wait_for("1 run")?;
    let chevron_x = |app: &Headless| -> Result<Points, String> {
        let screen = app.screen();
        let detail = screen.layout("1 run")?.unwrap().bounds;
        let arrow = screen
            .layout("id:chat-process >> id:chat-disclosure-chevron")?
            .unwrap()
            .bounds;
        assert_eq!(arrow.origin.x - detail.right(), px(8.));
        Ok(arrow.origin.x)
    };
    let initial = chevron_x(&app)?;
    app.set_viewport(Size::new(px(540.), px(844.)))?;
    assert_eq!(chevron_x(&app)?, initial);
    Ok(())
}

#[test]
fn completed_group_and_steps_have_independent_disclosures() -> Result<(), String> {
    let mut app = start();
    app.wait_for("Processed 3 steps")?;
    app.wait_for("1 run")?;
    assert!(!app.shows("Thought process"));
    app.press("role:button[Processed 3 steps — 1 run]")?;
    app.wait_for("Ran ls -la")?;
    assert_eq!(app.screen().count("id:chat-thinking")?, 2);
    assert!(!app.shows("first thought"));
    assert!(!app.shows("hidden output"));
    app.press("id:chat-thinking >> nth=0")?;
    app.wait_for("first thought")?;
    app.press("id:chat-tool")?;
    app.wait_for("hidden output")?;
    app.press("id:chat-process")?;
    app.wait_for_gone("first thought", Duration::from_secs(2))?;
    app.press("id:chat-process")?;
    app.wait_for("first thought")?;
    app.wait_for("hidden output")?;
    app.press("id:chat-tool")?;
    app.wait_for_gone("hidden output", Duration::from_secs(2))?;
    app.press("id:history")?;
    app.wait_for("earlier prompt")?;
    app.wait_for("first thought")?;
    assert!(!app.shows("last thought"));
    Ok(())
}

#[test]
fn live_preview_and_manual_fold_respect_approval_overrides() -> Result<(), String> {
    let mut app = start();
    app.wait_for("Processed 3 steps")?;
    app.press("turn-live")?;
    app.wait_for("Working · 3 steps")?;
    // Live tail defaults to a closed body with a read-only 2-step preview.
    assert_eq!(app.screen().count("id:chat-process-preview")?, 1);
    assert_eq!(app.screen().count("id:chat-thinking")?, 0);
    assert_eq!(app.screen().count("id:chat-tool")?, 0);

    // Reader opens the group body manually; manual choice survives updates.
    app.press("id:chat-process")?;
    assert_eq!(app.screen().count("id:chat-process-preview")?, 0);
    assert_eq!(app.screen().count("id:chat-thinking")?, 2);
    assert_eq!(app.screen().count("id:chat-tool")?, 1);
    app.press("id:run")?;
    app.press("id:stream")?;
    app.wait_for("Working · 4 steps")?;
    assert_eq!(app.screen().count("id:chat-thinking")?, 3);

    // Inner thinking details expand inside the open group body.
    app.press("role:button[Thinking…]")?;
    app.wait_for("new thought")?;
    app.press("id:delta")?;
    app.wait_for("new thought updated")?;

    // Reader closes again: body rows unmount and read-only preview returns.
    app.press("id:chat-process")?;
    app.wait_for_gone("id:chat-tool", Duration::from_secs(2))?;
    assert_eq!(app.screen().count("id:chat-process-preview")?, 1);
    assert_eq!(app.screen().count("id:chat-thinking")?, 0);

    // Approval overrides the manual fold and forces the body open.
    app.press("id:approval")?;
    app.wait_for("Awaiting approval · 4 steps")?;
    app.wait_for("Needs approval to run ls -la")?;
    let approval = app
        .screen()
        .accessibility(Some("id:chat-process"))?
        .unwrap();
    assert!(approval.disabled);
    assert_eq!(approval.expanded, Some(true));
    assert_eq!(app.screen().count("id:chat-thinking")?, 3);

    // When approval clears, the reader's manual fold (closed) is restored.
    app.press("id:done")?;
    app.wait_for_gone("id:chat-tool", Duration::from_secs(2))?;
    assert_eq!(app.screen().count("id:chat-process-preview")?, 1);
    assert_eq!(app.screen().count("id:chat-thinking")?, 0);
    Ok(())
}

#[test]
fn chinese_group_settles_and_displays_failure_in_dark_mode() -> Result<(), String> {
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<Fixture>());
    config.environment.locale = Locale::parse("zh-CN").unwrap();
    config.environment.locale_settings.languages =
        nsh_core::platform::Languages::one(config.environment.locale);
    config.environment.color_scheme = ColorScheme::Dark;
    config.environment.reduce_motion = true;
    let mut app = Headless::start(config).unwrap();
    app.wait_for("已处理 3 步")?;
    app.wait_for("运行 1")?;
    app.press("turn-live")?;
    app.press("id:run")?;
    app.wait_for("正在处理 · 3 步")?;
    app.wait_for("last thought")?;
    app.press("id:fail")?;
    app.wait_for("1 项失败：运行失败：ls -la · 运行 1")?;
    // Live tail keeps its preview even after a tool fails, until the turn ends.
    assert!(app.shows("last thought"));
    assert_eq!(app.screen().count("id:chat-thinking")?, 0);
    app.press("id:chat-process")?;
    app.wait_for("运行失败：ls -la")?;
    app.press("id:done")?;
    app.wait_for("已运行 ls -la")?;
    Ok(())
}

#[component]
fn LiveGapFixture() -> impl IntoElement {
    let chat = Chat::new(signal(vec![Route::Home]));
    chat.phase.set(Phase::Online);
    chat.current.set(Some(Session {
        id: 5,
        title: "Gap".into(),
        agent: "Fake".into(),
        agent_id: None,
        last_message: None,
        status: Status::Running,
        writable: true,
        pinned: false,
        updated_at_ms: None,
    }));
    chat.messages.set(vec![
        thought(1, "first thought snippet"),
        tool(2, ToolStatus::Done),
    ]);
    view()
        .flex_1()
        .child(chat.conversation())
        .child(
            button()
                .test_id("append-thinking")
                .child(text("append-thinking"))
                .on_press(move || {
                    chat.messages.update(|items| {
                        items.push(Message::Thinking {
                            id: 3,
                            text: "second".into(),
                            streaming: true,
                            duration_ms: None,
                        })
                    });
                }),
        )
        .child(
            button()
                .test_id("finish-turn")
                .child(text("finish-turn"))
                .on_press(move || {
                    chat.messages.update(|items| {
                        for item in items.iter_mut() {
                            match item {
                                Message::Thinking { streaming, .. } => *streaming = false,
                                Message::Tool { status, .. } => *status = ToolStatus::Done,
                                _ => {}
                            }
                        }
                    });
                    chat.current.update(|current| {
                        if let Some(session) = current {
                            session.status = Status::Idle;
                        }
                    });
                }),
        )
}

#[test]
fn live_group_stays_live_across_item_idle_gaps_and_settles_at_turn_end() -> Result<(), String> {
    let mut app = Headless::start(EngineConfig::new(nsh_testing::windowed_root::<
        LiveGapFixture,
    >()))
    .map_err(|e| e.to_string())?;
    // Turn is Running, all items are Done: group header and read-only preview
    // follow the turn, while the group body itself stays collapsed.
    app.wait_for("Working · 2 steps")?;
    app.wait_for("Ran ls -la")?;
    app.wait_for("first thought snippet")?;
    assert_eq!(app.screen().count("id:chat-process-preview")?, 1);
    assert_eq!(app.screen().count("id:chat-thinking")?, 0);
    assert_eq!(app.screen().count("id:chat-tool")?, 0);

    // Appending another thinking step keeps the group trailing and live.
    app.press("append-thinking")?;
    app.wait_for("Working · 3 steps")?;
    assert_eq!(app.screen().count("id:chat-process-preview")?, 1);
    assert_eq!(app.screen().count("id:chat-tool")?, 0);

    // Turn finishes: group settles once and the preview disappears because the
    // reader never opened the body.
    app.press("finish-turn")?;
    app.wait_for("Processed 3 steps")?;
    app.wait_for_gone("id:chat-process-preview", Duration::from_secs(2))?;
    assert!(!app.shows("first thought snippet"));
    assert_eq!(app.screen().count("id:chat-tool")?, 0);
    Ok(())
}

fn long_command() -> String {
    format!("ls -la /{}\nprintf 'two  spaces'", "workspace/".repeat(20))
}

#[component]
fn LongTool() -> impl IntoElement {
    let chat = Chat::new(signal(vec![Route::Home]));
    chat.messages.set(vec![
        thought(1, "before"),
        Message::Tool {
            id: 2,
            name: "Bash".into(),
            summary: long_command(),
            status: ToolStatus::Done,
            output: Some("command output".into()),
        },
    ]);
    let row = computed(move || chat.timeline_rows.with(|rows| rows.first().copied()));
    timeline_row(chat, row)
}

#[test]
fn expanded_tool_wraps_the_full_command_below_a_short_header() -> Result<(), String> {
    for scheme in [ColorScheme::Light, ColorScheme::Dark] {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<LongTool>());
        config.environment.color_scheme = scheme;
        config.environment.reduce_motion = true;
        config.viewport = Size::new(px(350.), px(844.));
        let mut app = Headless::start(config).unwrap();
        app.wait_for("id:chat-process")?;
        app.press("id:chat-process")?;
        app.wait_for("id:chat-tool")?;
        let command = long_command();
        let title = format!("Ran {}…", command.chars().take(160).collect::<String>());
        assert!(app.screen().texts().contains(&title.as_str()));
        assert!(!app.shows(&command));
        app.press("id:chat-tool")?;
        app.wait_for("command output")?;
        assert!(app.screen().texts().contains(&command.as_str()));
        let detail = app.screen().layout("text:/^ls -la/")?.unwrap();
        assert!(detail.bounds.size.height > px(2. * 18.));
        app.press("id:chat-tool")?;
        app.wait_for_gone("command output", Duration::from_secs(2))?;
        assert!(!app.shows(&command));
    }
    Ok(())
}

#[component]
fn SingleSteps() -> impl IntoElement {
    let chat = Chat::new(signal(vec![Route::Home]));
    chat.messages.set(vec![
        Message::Thinking {
            id: 1,
            text: "hidden thought".into(),
            streaming: false,
            duration_ms: Some(1200),
        },
        Message::Notice {
            id: 2,
            text: "notice".into(),
            tone: NoticeTone::Info,
        },
        tool(3, ToolStatus::Done),
    ]);
    view().w_full().child(each(
        move || chat.timeline_rows.get(),
        |r: &TimelineRow| r.id,
        move |r, _| timeline_row(chat, computed(move || Some(r.get()))),
    ))
}

#[test]
fn single_steps_remain_collapsed_and_keyboard_accessible() -> Result<(), String> {
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<SingleSteps>());
    config.environment.os = Os::MacOs;
    config.environment.idiom = Idiom::Desktop;
    let mut app = Headless::start(config).unwrap();
    app.wait_for("Thought for 1s")?;
    app.wait_for("Ran ls -la")?;
    assert!(!app.shows("id:chat-process"));
    assert!(!app.shows("hidden thought"));
    app.press_key("tab")?;
    app.press_key("enter")?;
    app.wait_for("hidden thought")?;
    app.press_key("space")?;
    app.wait_for_gone("hidden thought", Duration::from_secs(2))?;
    app.press("id:chat-tool")?;
    app.wait_for("hidden output")?;
    app.press("id:chat-tool")?;
    app.wait_for_gone("hidden output", Duration::from_secs(2))?;
    Ok(())
}

#[test]
fn user_bubbles_and_assistant_cards_use_the_new_visual_hierarchy() -> Result<(), String> {
    let mut app = start();
    app.wait_for("id:chat-process")?;
    // Insert a user message and an assistant reply through the fixture's flow by opening a fresh fixture.
    #[component]
    fn BubbleFixture() -> impl IntoElement {
        let chat = Chat::new(signal(vec![Route::Home]));
        chat.phase.set(Phase::Online);
        chat.current.set(Some(Session {
            id: 9,
            title: "Design".into(),
            agent: "Claude".into(),
            agent_id: None,
            last_message: None,
            status: Status::Idle,
            writable: true,
            pinned: false,
            updated_at_ms: None,
        }));
        chat.messages.set(vec![
            Message::User {
                id: 1,
                text: "Help me redesign the home page".into(),
                thumbnails: vec![],
            },
            Message::Assistant {
                id: 2,
                text: "Here is a clean card layout.".into(),
                streaming: false,
            },
        ]);
        view().w_full().h(px(640.)).child(chat.conversation())
    }
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<BubbleFixture>());
    config.environment.color_scheme = ColorScheme::Light;
    let mut app = Headless::start(config).map_err(|e| e.to_string())?;
    app.wait_for("id:chat-user-bubble")?;
    app.wait_for("id:chat-assistant-agent")?;
    let bubble_bg = app
        .screen()
        .view_style("id:chat-user-bubble")?
        .unwrap()
        .background_color
        .unwrap();
    assert_eq!(bubble_bg, nsh_core::Color::from(ACCENT_TINT.light).0);
    Ok(())
}

#[test]
fn approval_panel_stacks_always_allow_below_primary_actions() -> Result<(), String> {
    #[component]
    fn ApprovalFixture() -> impl IntoElement {
        let chat = Chat::new(signal(vec![Route::Home]));
        chat.phase.set(Phase::Online);
        chat.current.set(Some(Session {
            id: 10,
            title: "Approve".into(),
            agent: "Claude".into(),
            agent_id: None,
            last_message: None,
            status: Status::Approval,
            writable: true,
            pinned: false,
            updated_at_ms: None,
        }));
        chat.capabilities.update(|c| {
            c.approvals = true;
            c.allow_always = true;
        });
        chat.interaction.set(Some(Interaction::Approval {
            request_id: "req-1".into(),
            tool: "Bash".into(),
            summary: "cargo test -p peno-link".into(),
        }));
        view().w_full().h(px(700.)).child(chat.conversation())
    }
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<ApprovalFixture>());
    config.environment.color_scheme = ColorScheme::Light;
    let mut app = Headless::start(config).map_err(|e| e.to_string())?;
    app.wait_for("id:chat-approval-panel")?;
    app.wait_for("id:chat-deny")?;
    app.wait_for("id:chat-allow-once")?;
    app.wait_for("id:chat-allow-always")?;
    let b = |s| app.screen().layout(s).unwrap().unwrap().bounds;
    let deny = b("id:chat-deny");
    let allow_once = b("id:chat-allow-once");
    let always = b("id:chat-allow-always");
    assert_eq!(
        deny.origin.y, allow_once.origin.y,
        "Deny and Allow once share the primary row"
    );
    assert!(
        always.origin.y >= allow_once.bottom(),
        "Always allow sits on its own row below"
    );
    let deny_bg = app
        .screen()
        .view_style("id:chat-deny")?
        .unwrap()
        .background_color;
    assert_eq!(
        deny_bg,
        Some(nsh_core::Color::from(RED.opacity(0.10).light).0)
    );
    Ok(())
}
