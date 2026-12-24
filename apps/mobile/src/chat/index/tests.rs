use super::*;
use nsh_core::platform::Locale;
use nsh_engine::{ColorScheme, EngineConfig};
use nsh_testing::Headless;

fn snapshot(id: &str) -> View {
    View::Sessions {
        workspace: "Demo".into(),
        workspace_count: 2,
        agent: Some("Future Agent".into()),
        agents: vec![
            AgentOption {
                id: "future".into(),
                name: "Future Agent".into(),
            },
            AgentOption {
                id: "other".into(),
                name: "Other Agent".into(),
            },
        ],
        agent_icons: BTreeMap::from([
            ("future".into(), ui::ICON_SEARCH.into()),
            ("invalid".into(), "not an SVG".into()),
        ]),
        sessions: vec![Session {
            id: 7,
            title: "Review".into(),
            agent: "Future Agent".into(),
            agent_id: Some(id.into()),
            last_message: Some("All tests passed.".into()),
            status: Status::Idle,
            writable: false,
            pinned: true,
            updated_at_ms: Some(chrono::Utc::now().timestamp_millis() as u64 - 150_000),
        }],
        truncated: false,
        capabilities: Capabilities::default(),
    }
}

#[component]
fn Fixture() -> impl IntoElement {
    let routes = signal(vec![Route::Home]);
    let chat = Chat::new(signal(String::new()), routes);
    chat.active_workspace.set(1);
    chat.workspaces.set(vec![
        Workspace {
            id: 1,
            name: "Demo".into(),
        },
        Workspace {
            id: 2,
            name: "Studio".into(),
        },
    ]);
    chat.apply(snapshot("future"), false);
    let (tx, mut rx) = mpsc::channel(1);
    chat.commands.replace(Some(tx));
    let sent = signal(String::new());
    spawn(async move {
        while let Some(command) = rx.recv().await {
            sent.set(match command {
                Command::Open { session } => format!("Opened {session}"),
                Command::New { agent: Some(agent) } => format!("Created {agent}"),
                Command::Workspaces {} => "Opened workspaces".into(),
                _ => panic!("unexpected command"),
            });
        }
    });
    view()
        .flex_1()
        .child(nav_stack().w_full().flex_1().child(chat.home_page(routes)))
        .child(text(move || sent.get()))
        .child(
            button()
                .child(text("Replace"))
                .on_press(move || chat.apply(snapshot("invalid"), false)),
        )
        .child(
            button()
                .child(text("One"))
                .on_press(move || chat.agents.update(|agents| agents.truncate(1))),
        )
        .child(
            button()
                .child(text("None"))
                .on_press(move || chat.agents.set(vec![])),
        )
        .child(
            button()
                .child(text("Empty"))
                .on_press(move || chat.sessions.set(vec![])),
        )
        .child(button().child(text("Update preview")).on_press(move || {
            chat.sessions.update(|sessions| {
                let row = &mut sessions[0];
                row.last_message = match row.last_message.as_deref() {
                    Some("All tests passed.") => Some("A long reply with more details. ".repeat(3)),
                    _ => None,
                };
            });
        }))
        .child(button().child(text("Switch")).on_press(move || {
            let mut next = snapshot("future");
            if let View::Sessions {
                workspace,
                workspace_count,
                truncated,
                ..
            } = &mut next
            {
                *workspace = "A very long folder name for a narrow phone".into();
                *workspace_count = 1;
                chat.workspaces.set(vec![Workspace {
                    id: 1,
                    name: workspace.clone(),
                }]);
                *truncated = true;
            }
            chat.apply(next, false);
        }))
        .child(button().child(text("Many")).on_press(move || {
            let sample = chat.sessions.get_untracked()[0].clone();
            chat.sessions.set(
                (1..=96)
                    .map(|index| Session {
                        id: index,
                        title: format!("Session {index}"),
                        last_message: Some(format!("Reply {index}")),
                        pinned: false,
                        writable: true,
                        ..sample.clone()
                    })
                    .collect(),
            );
        }))
}

fn start(scheme: ColorScheme, scale: f32) -> Headless {
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<Fixture>());
    config.environment.color_scheme = scheme;
    config.environment.reduce_motion = scheme == ColorScheme::Dark;
    config.environment.font_scale = scale;
    config.viewport = Size::new(px(350.), px(844.));
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:chat-open-7").unwrap();
    app
}

#[test]
fn session_icon_and_compact_age_share_the_trailing_edge() -> Result<(), String> {
    for (scheme, scale) in [(ColorScheme::Light, 1.), (ColorScheme::Dark, 1.5)] {
        let mut app = start(scheme, scale);
        let icon = "id:chat-open-7 >> id:chat-agent-icon";
        let preview = "id:chat-open-7 >> text:All tests passed.";
        assert!(!app.shows("id:chat-open-7 >> text:Future Agent"));
        let age = "id:chat-open-7 >> text:2m";
        app.wait_for(icon)?;
        let bounds = |selector| app.screen().layout(selector).unwrap().unwrap().bounds;
        let mark = bounds(icon);
        assert_eq!(mark.size, Size::new(px(24.), px(24.)));
        let tile = app.screen().view_style(icon)?.unwrap();
        let muted = nsh_base::Theme::default().muted.opacity(0.8);
        let background = if scheme == ColorScheme::Dark {
            muted.dark
        } else {
            muted.light
        };
        assert_eq!(
            tile.background_color,
            Some(nsh_core::Color::from(background).0)
        );
        assert_eq!(tile.corner_radii, [px(24. * 0.28); 4]);
        let title = bounds("id:chat-open-7 >> text:Review");
        let label = bounds(preview);
        let time = bounds(age);
        assert_eq!(title.origin.x, label.origin.x);
        assert!(title.right() <= mark.origin.x && label.right() <= time.origin.x);
        let dot = bounds("id:chat-open-7 >> id:chat-status-dot");
        assert!(dot.right() < title.origin.x);
        assert_eq!(dot.center().y, title.center().y);
        assert_eq!(mark.center().y, title.center().y);
        assert_eq!(mark.right(), time.right());
        assert!(mark.bottom() <= time.origin.y);
        assert_eq!(time.origin.y, label.origin.y);
        let row = app.screen().accessibility(Some("id:chat-open-7"))?.unwrap();
        assert_eq!(
            row.name,
            "Review, Future Agent, All tests passed., Read-only, Pinned, 2 minutes ago"
        );
        app.press("id:chat-search-open")?;
        app.type_text("id:chat-search", "future")?;
        app.wait_for(icon)?;
        app.press("Replace")?;
        app.wait_for_gone(icon, Duration::from_secs(2))?;
        app.wait_for(preview)?;
        assert!(!app.shows("id:chat-open-7 >> text:Future Agent"));
        assert_eq!(app.screen().input_text("id:chat-search")?, Some("future"));
        assert_eq!(
            app.screen().layout(preview)?.unwrap().bounds.origin.x,
            label.origin.x
        );
        assert_eq!(
            app.screen().layout(age)?.unwrap().bounds.right(),
            time.right()
        );
    }
    Ok(())
}

#[component]
fn WorkspaceFlow() -> impl IntoElement {
    let routes = signal(vec![Route::Home]);
    let chat = Chat::new(signal(String::new()), routes);
    let (tx, mut rx) = mpsc::channel(1);
    chat.commands.replace(Some(tx));
    chat.phase.set(Phase::Online);
    chat.refresh.replace(true);
    chat.flush_navigation();
    let opened = signal(0);
    spawn(async move {
        let mut active = 1;
        let mut first_attempt = true;
        while let Some(command) = rx.recv().await {
            let reply = match command {
                Command::Workspaces {} => View::Workspaces {
                    active,
                    workspaces: [1, 2]
                        .map(|id| Workspace {
                            id,
                            name: "Demo".into(),
                        })
                        .to_vec(),
                },
                Command::List {} => snapshot("future"),
                Command::SelectWorkspace { workspace: 2 } if first_attempt => {
                    first_attempt = false;
                    View::Error {
                        reason: Problem::Missing,
                    }
                }
                Command::SelectWorkspace { workspace: 2 } => {
                    active = 2;
                    let mut reply = snapshot("future");
                    if let View::Sessions { sessions, .. } = &mut reply {
                        sessions[0].id = 8;
                        sessions[0].title = "Second workspace".into();
                    }
                    reply
                }
                Command::Open { session } => {
                    assert_eq!(active, 2);
                    opened.set(session);
                    break;
                }
                other => panic!("Unexpected command: {other:?}"),
            };
            batch(|| {
                chat.pending.set(false);
                chat.apply(reply, false);
                chat.flush_navigation();
            });
        }
    });
    view()
        .flex_1()
        .child(nav_stack().w_full().flex_1().child(chat.home_page(routes)))
        .child(text(move || format!("Opened {}", opened.get())))
}

#[test]
fn workspace_switch_retries_by_id_and_never_relabels_the_previous_sessions() -> Result<(), String> {
    let mut app = Headless::start(EngineConfig::new(
        nsh_testing::windowed_root::<WorkspaceFlow>(),
    ))
    .unwrap();
    app.wait_for("id:chat-open-7")?;
    app.press("id:workspace-2")?;
    app.wait_for("Workspace unavailable. Choose another workspace.")?;
    assert!(app.screen().selected("id:workspace-1")?);
    app.wait_for("id:chat-open-7")?;
    app.press("id:workspace-2")?;
    app.wait_for("id:chat-open-8 >> text:Second workspace")?;
    assert!(!app.shows("id:chat-error"));
    assert!(!app.shows("id:chat-open-7"));
    assert!(!app.screen().selected("id:workspace-1")?);
    assert!(app.screen().selected("id:workspace-2")?);
    assert_eq!(app.screen().count("id:chat-open-8")?, 1);
    let bounds = |s| app.screen().layout(s).unwrap().unwrap().bounds;
    assert!(bounds("id:workspace-2").bottom() <= bounds("id:chat-open-8").origin.y);
    app.press("id:chat-open-8")?;
    app.wait_for("Opened 8")
}

#[component]
fn LegacyList() -> impl IntoElement {
    let routes = signal(vec![Route::Home]);
    let chat = Chat::new(signal(String::new()), routes);
    let list = |revision, workspace: &str| {
        let mut view = snapshot("future");
        if let View::Sessions {
            workspace: name,
            sessions,
            ..
        } = &mut view
        {
            *name = workspace.to_owned();
            sessions[0].last_message = None;
            sessions[0].updated_at_ms = Some(revision);
        }
        view
    };
    chat.active_workspace.set(1);
    chat.workspaces.set(vec![Workspace {
        id: 1,
        name: "Demo".into(),
    }]);
    chat.apply(list(1, "Demo"), false);
    let return_to_list = move || {
        let session = chat.sessions.get_untracked()[0].clone();
        chat.apply(
            View::Conversation {
                session,
                messages: vec![
                    Message::User {
                        id: 1,
                        text: "Earlier question".into(),
                        thumbnails: vec![],
                    },
                    Message::Assistant {
                        id: 2,
                        text: "Latest\n  reply".into(),
                        streaming: false,
                    },
                    Message::Thinking {
                        id: 3,
                        text: "Not a preview".into(),
                        streaming: false,
                        duration_ms: None,
                    },
                ],
                interaction: None,
                queued: vec![],
                controls: empty_controls(),
                has_more: false,
                truncated: false,
                capabilities: Capabilities::default(),
            },
            false,
        );
        chat.apply(list(1, "Demo"), false);
    };
    view()
        .flex_1()
        .child(nav_stack().w_full().flex_1().child(chat.home_page(routes)))
        .child(button().child(text("Return")).on_press(return_to_list))
        .child(
            button()
                .child(text("Refresh"))
                .on_press(move || chat.apply(list(1, "Demo"), false)),
        )
        .child(
            button()
                .child(text("Newer"))
                .on_press(move || chat.apply(list(2, "Demo"), false)),
        )
        .child(
            button()
                .child(text("Other"))
                .on_press(move || chat.apply(list(1, "Other"), false)),
        )
}

#[test]
fn missing_previews_reuse_only_the_same_conversation_revision() -> Result<(), String> {
    for change in ["Newer", "Other"] {
        let mut app =
            Headless::start(EngineConfig::new(nsh_testing::windowed_root::<LegacyList>())).unwrap();
        let unavailable = "id:chat-open-7 >> text:No preview available";
        app.wait_for(unavailable)?;
        app.press("Return")?;
        app.wait_for("id:chat-open-7 >> text:Latest reply")?;
        app.press("Refresh")?;
        app.wait_for("id:chat-open-7 >> text:Latest reply")?;
        app.press(change)?;
        app.wait_for(unavailable)?;
    }
    Ok(())
}

#[test]
fn long_and_missing_previews_keep_the_time_visible() -> Result<(), String> {
    let mut app = start(ColorScheme::Dark, 1.5);
    let preview = "id:chat-open-7 >> id:chat-last-message";
    let time = "id:chat-open-7 >> text:2m";
    let initial = app.screen().layout(preview)?.unwrap().bounds;
    let age = app.screen().layout(time)?.unwrap().bounds;
    app.press("Update preview")?;
    app.wait_for("id:chat-open-7 >> text:/A long reply/")?;
    let updated = app.screen().layout(preview)?.unwrap().bounds;
    assert_eq!(updated.size.height, initial.size.height);
    assert!(updated.right() <= age.origin.x, "{updated:?}, {age:?}");
    assert_eq!(app.screen().layout(time)?.unwrap().bounds, age);
    app.press("Update preview")?;
    app.wait_for("id:chat-open-7 >> text:No preview available")?;
    assert!(!app.shows("id:chat-open-7 >> text:Future Agent"));
    app.wait_for("role:button[Review, Future Agent, Read-only, Pinned, 2 minutes ago]")
}

#[test]
fn dividers_only_appear_between_sessions_and_align_with_the_preview() -> Result<(), String> {
    for (scheme, scale) in [(ColorScheme::Light, 1.), (ColorScheme::Dark, 1.5)] {
        let mut app = start(scheme, scale);
        let line = "id:chat-session-divider";
        assert!(!app.shows(line));
        app.press("Many")?;
        app.wait_for("id:chat-open-2 >> text:Reply 2")?;
        app.wait_for(line)?;
        let bounds = |selector| app.screen().layout(selector).unwrap().unwrap().bounds;
        let first = bounds("id:chat-open-1");
        let next = bounds("id:chat-open-2");
        let preview = bounds("id:chat-open-1 >> text:Reply 1");
        let divider = bounds("id:chat-session-divider >> nth=0");
        assert!(preview.size.width > px(0.) && preview.size.height > px(0.));
        assert_eq!(divider.origin.x, preview.origin.x);
        assert_eq!(divider.right(), bounds("id:chat-open-1 >> text:2m").right());
        assert!(divider.size.height > px(0.) && divider.size.height <= px(1.));
        assert!(first.bottom() <= divider.origin.y && divider.bottom() <= next.origin.y);
        app.press("id:chat-search-open")?;
        app.type_text("id:chat-search", "Session 96")?;
        app.wait_for("id:chat-open-96 >> text:Reply 96")?;
        app.wait_for_gone(line, Duration::from_secs(2))?;
    }
    Ok(())
}

#[test]
fn workspace_folds_its_sessions_in_place_and_keeps_the_fold_on_refresh() -> Result<(), String> {
    let mut app = start(ColorScheme::Light, 1.);
    app.wait_for("role:button[Demo, 1 session]")?;
    let bounds = |selector| app.screen().layout(selector).unwrap().unwrap().bounds;
    let first = bounds("id:workspace-1");
    let row = bounds("id:chat-open-7");
    assert!(first.bottom() <= row.origin.y && row.bottom() <= bounds("id:workspace-2").origin.y);
    assert_eq!(bounds("text:Demo").origin.x, bounds("text:Review").origin.x);
    app.press("id:workspace-1")?;
    app.wait_for_gone("id:chat-open-7", Duration::from_secs(2))?;
    app.press("Replace")?;
    assert_eq!(
        app.screen()
            .accessibility(Some("id:workspace-1"))?
            .unwrap()
            .expanded,
        Some(false)
    );
    assert!(!app.shows("No sessions yet"));
    app.press("Many")?;
    app.wait_for("id:workspace-1 >> text:96 sessions")?;
    assert!(!app.shows("id:chat-open-1"));
    app.press("id:workspace-1")?;
    app.wait_for("id:chat-open-1")?;
    app.press("Empty")?;
    app.wait_for("id:workspace-1 >> text:0 sessions")?;
    app.wait_for("No sessions yet")
}

#[test]
fn partial_session_counts_follow_the_folder_and_survive_search() -> Result<(), String> {
    let mut app = start(ColorScheme::Dark, 1.5);
    app.press("Switch")?;
    let count = "id:workspace-1 >> text:Showing 1 session";
    app.wait_for(count)?;
    let name = app
        .screen()
        .layout("id:workspace-1 >> text:/A very long folder/")?
        .unwrap();
    let sessions = app.screen().layout(count)?.unwrap();
    assert!(!name.clipped && !sessions.clipped);
    assert!(sessions.bounds.origin.y >= name.bounds.bottom());
    app.press("id:workspace-1")?;
    app.press("id:chat-search-open")?;
    app.wait_for("Recent sessions only")?;
    app.wait_for("id:chat-open-7")?;
    app.press("id:chat-search-cancel")?;
    app.wait_for(count)?;
    assert!(!app.shows("id:chat-open-7"));
    app.press("Replace")?;
    app.wait_for("id:workspace-1 >> text:1 session")
}

#[test]
fn search_opens_in_the_header_and_clears_or_cancels() -> Result<(), String> {
    let mut app = start(ColorScheme::Light, 1.);
    app.wait_for("id:chat-open-7")?;
    assert!(!app.shows("id:chat-search"));
    let search = app.screen().layout("id:chat-search-open")?.unwrap().bounds;
    let add = app.screen().layout("id:chat-new")?.unwrap().bounds;
    let list = app.screen().layout("id:chat-sessions")?.unwrap().bounds;
    assert!(search.right() <= add.origin.x && search.origin.x > px(175.));
    assert_eq!(list.size.width, px(350.));
    assert!(add.origin.y < list.origin.y && add.size.height >= px(44.));
    app.wait_for("id:workspace-2 >> text:Studio")?;
    app.press("role:button[Search sessions]")?;
    assert!(!app.shows("id:chat-folders"));
    let bar = app.screen().layout("id:chat-search-bar")?.unwrap().bounds;
    let cancel = app
        .screen()
        .layout("id:chat-search-cancel")?
        .unwrap()
        .bounds;
    let results = app.screen().layout("id:chat-sessions")?.unwrap().bounds;
    assert_eq!(list, results, "Search must not add a second toolbar");
    assert!(
        bar.right() <= cancel.origin.x && bar.size.width > px(210.),
        "{bar:?}, {cancel:?}"
    );
    assert_eq!(bar.center().y, cancel.center().y);
    assert!(!app.shows("id:chat-new"));
    app.press_key("z")?;
    app.wait_for("No matching sessions")?;
    assert_eq!(app.screen().input_text("id:chat-search")?, Some("z"));
    let clear = app.screen().layout("id:chat-search-clear")?.unwrap().bounds;
    assert!(clear.right() < bar.right() && clear.size.width >= px(44.));
    assert_eq!(
        app.screen().layout("id:chat-search-bar")?.unwrap().bounds,
        bar
    );
    app.press("role:button[Clear search]")?;
    app.wait_for("id:chat-open-7")?;
    app.press_key("r")?;
    assert_eq!(app.screen().input_text("id:chat-search")?, Some("r"));
    app.type_text("id:chat-search", "EV")?;
    app.wait_for("id:chat-open-7")?;
    app.press("id:chat-search-cancel")?;
    app.wait_for("id:workspace-1")?;
    app.press("id:chat-search-open")?;
    assert_eq!(app.screen().input_text("id:chat-search")?, Some(""));
    app.press_key("escape")?;
    app.wait_for("id:chat-search-open")?;
    app.press("id:workspace-2")?;
    app.wait_for("Opened workspaces")
}

#[test]
fn chinese_search_has_named_actions_and_a_reversible_empty_state() -> Result<(), String> {
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<Fixture>());
    config.environment.locale = Locale::parse("zh-CN").unwrap();
    config.environment.color_scheme = ColorScheme::Dark;
    config.environment.reduce_motion = true;
    config.viewport = Size::new(px(320.), px(640.));
    let mut app = Headless::start(config).unwrap();
    app.wait_for("role:button[Demo，1 个会话]")?;
    app.wait_for("id:workspace-1 >> text:1 个会话")?;
    app.wait_for("role:button[Studio]")?;
    app.wait_for("role:button[新建会话]")?;
    app.press("role:button[搜索会话]")?;
    app.type_text("id:chat-search", "不存在")?;
    app.wait_for("没有匹配的会话")?;
    app.compose("id:chat-search", "pin")?;
    app.press("role:button[清除搜索内容]")?;
    app.wait_for("id:chat-open-7")?;
    app.press_key("r")?;
    assert_eq!(app.screen().input_text("id:chat-search")?, Some("r"));
    app.press("role:button[取消]")?;
    app.wait_for("id:chat-open-7 >> text:2m")?;
    app.wait_for("role:button[Review, Future Agent, All tests passed., 只读, 已置顶, 2 分钟前]")
}

#[test]
fn new_session_chooses_an_agent_or_starts_the_only_one() -> Result<(), String> {
    let mut app = start(ColorScheme::Light, 1.);
    app.press("role:button[New session]")?;
    app.wait_for("id:chat-agent-future")?;
    app.press("id:chat-agent-other >> text:Other Agent")?;
    app.wait_for("Created other")?;
    assert!(!app.screen().enabled("id:chat-new")?);
    let mut app = start(ColorScheme::Dark, 1.);
    app.press("One")?;
    app.press("id:chat-new")?;
    app.wait_for("Created future")?;
    let mut app = start(ColorScheme::Dark, 1.);
    app.press("Empty")?;
    app.wait_for("No sessions yet")?;
    app.press("None")?;
    app.wait_for("text:/Enable an agent/")?;
    assert!(!app.screen().enabled("id:chat-new")?);
    Ok(())
}

#[test]
fn recycled_rows_open_the_filtered_session_at_large_type() -> Result<(), String> {
    let mut app = start(ColorScheme::Dark, 1.5);
    app.press("Many")?;
    app.wait_for("id:chat-open-1")?;
    app.scroll("id:chat-sessions", px(1800.))?;
    app.wait_for_gone("id:chat-open-1", Duration::from_secs(2))?;
    app.scroll("id:chat-sessions", px(10000.))?;
    app.wait_for("id:chat-open-96 >> text:Reply 96")?;
    app.wait_for("id:workspace-2")?;
    app.press("id:chat-search-open")?;
    app.type_text("id:chat-search", "93")?;
    app.wait_for("id:chat-open-93 >> text:Session 93")?;
    app.wait_for("id:chat-open-93 >> text:Reply 93")?;
    let title = app.screen().layout("text:Session 93")?.unwrap();
    assert!(!title.clipped && title.bounds.size.height > px(0.));
    app.press("id:chat-open-93")?;
    app.wait_for("Opened 93")
}
