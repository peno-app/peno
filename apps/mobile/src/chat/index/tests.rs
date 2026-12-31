use super::*;
use nsh_core::platform::Locale;
use nsh_engine::{ColorScheme, EngineConfig};
use nsh_testing::Headless;
use probe::app::Workspace;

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
        sessions: vec![Session {
            id: 7,
            title: "Review".into(),
            agent: "Future Agent".into(),
            agent_id: Some(id.into()),
            last_message: Some("All tests passed.".into()),
            status: Status::Idle,
            writable: false,
            pinned: true,
            draft: false,
            updated_at_ms: Some(chrono::Utc::now().timestamp_millis() as u64 - 150_000),
        }],
        truncated: false,
        capabilities: Capabilities::default(),
    }
}

#[component]
fn Fixture() -> impl IntoElement {
    let routes = signal(vec![Route::Home]);
    let chat = Chat::new(routes);
    chat.active_workspace.set(1);
    chat.workspace_expanded.set(HashSet::from([1]));
    chat.workspaces.set(vec![
        Workspace {
            id: 1,
            name: "Demo".into(),
            icon: None,
            sessions: vec![],
            truncated: false,
        },
        Workspace {
            id: 2,
            name: "Studio".into(),
            icon: None,
            sessions: vec![],
            truncated: false,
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
                Command::New { agent, workspace } => {
                    let who = agent.unwrap_or_else(|| "default".into());
                    match workspace {
                        Some(id) => format!("Created {who} in {id}"),
                        None => format!("Created {who}"),
                    }
                }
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
        .child(button().child(text("Single folder")).on_press(move || {
            chat.workspaces.update(|pages| pages.truncate(1));
            chat.active_workspace.set(1);
        }))
        .child(button().child(text("Active 2")).on_press(move || {
            chat.active_workspace.set(2);
            chat.workspace.set("Studio".into());
        }))
        .child(button().child(text("Many folders")).on_press(move || {
            chat.workspaces.set(
                (1..=12)
                    .map(|id| Workspace {
                        id,
                        name: format!("Folder {id}"),
                        icon: None,
                        sessions: Vec::new(),
                        truncated: false,
                    })
                    .collect(),
            );
            chat.active_workspace.set(1);
        }))
        .child(
            button()
                .child(text("None"))
                .on_press(move || chat.agents.set(vec![])),
        )
        .child(button().child(text("Empty")).on_press(move || {
            chat.workspaces.update(|pages| {
                pages[0].sessions.clear();
            });
        }))
        .child(button().child(text("Update preview")).on_press(move || {
            chat.workspaces.update(|pages| {
                let row = &mut pages[0].sessions[0];
                row.last_message = match row.last_message.as_deref() {
                    Some("All tests passed.") => Some("A long reply with more details. ".repeat(3)),
                    _ => None,
                };
            });
        }))
        .child(
            button()
                .test_id("fixture-switch")
                .child(text("Switch"))
                .on_press(move || {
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
                            icon: None,
                            sessions: vec![],
                            truncated: false,
                        }]);
                        *truncated = true;
                    }
                    chat.apply(next, false);
                }),
        )
        .child(button().child(text("Many")).on_press(move || {
            chat.workspaces.update(|pages| {
                let rows = &mut pages[0].sessions;
                let sample = rows[0].clone();
                *rows = (1..=96)
                    .map(|index| Session {
                        id: index,
                        title: format!("Session {index}"),
                        last_message: Some(format!("Reply {index}")),
                        pinned: false,
                        draft: false,
                        writable: true,
                        ..sample.clone()
                    })
                    .collect();
            });
        }))
}

fn start(scheme: ColorScheme, scale: f32) -> Headless {
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<Fixture>());
    config.environment.color_scheme = scheme;
    config.environment.reduce_motion = scheme == ColorScheme::Dark;
    config.environment.font_scale = scale;
    config.clock = nsh_engine::Clock::manual(std::time::SystemTime::UNIX_EPOCH);
    config.viewport = Size::new(px(350.), px(844.));
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:chat-open-7").unwrap();
    app
}

#[test]
fn flat_session_row_has_leading_icon_text_status_and_trailing_age() -> Result<(), String> {
    for (scheme, scale) in [(ColorScheme::Light, 1.), (ColorScheme::Dark, 1.5)] {
        let mut app = start(scheme, scale);
        let icon = "id:chat-open-7 >> id:chat-agent-icon";
        let preview = "id:chat-open-7 >> text:All tests passed.";
        assert!(
            !app.screen()
                .matches("id:chat-open-7 >> text:Future Agent")?
        );
        let age = "id:chat-open-7 >> text:2m";
        app.wait_for(icon)?;
        app.wait_for("id:chat-open-7 >> text:Unavailable")?;
        let bounds = |selector| app.screen().layout(selector).unwrap().unwrap().bounds;
        let mark = bounds(icon);
        assert_eq!(mark.size, Size::new(px(40.), px(40.)));
        let tile = app.screen().view_style(icon)?.unwrap();
        let background = SIDE;
        let background = if scheme == ColorScheme::Dark {
            background.dark
        } else {
            background.light
        };
        assert_eq!(
            tile.background_color,
            Some(nsh_core::Color::from(background).0)
        );
        assert_eq!(tile.corner_radii, [px(11.); 4]);
        let title = bounds("id:chat-open-7 >> text:Review");
        let label = bounds(preview);
        let time = bounds(age);
        let row = bounds("id:chat-open-7");
        // Leading icon tile sits left of the title; time sits on the title row at the trailing edge.
        assert_eq!(title.origin.x, mark.right() + px(14.));
        assert_eq!(mark.origin.x, row.origin.x + px(50.));
        assert_eq!(row.origin.x, px(0.));
        assert_eq!(row.right(), px(350.));
        assert!((title.center().y.0 - time.center().y.0).abs() <= 1.0);
        assert_eq!(time.right(), row.right() - px(18.));
        // Both statuses remain readable; a long preview gets its own full line.
        let unavailable = bounds("id:chat-open-7 >> text:Unavailable");
        let pinned = bounds("id:chat-open-7 >> text:Pinned");
        assert!(unavailable.origin.y >= title.bottom());
        assert!(pinned.right() <= time.right());
        assert!(label.origin.y > pinned.bottom());
        assert_eq!(label.origin.x, title.origin.x);
        assert_eq!(label.right(), time.right());
        assert_eq!(
            app.screen()
                .view_style("id:chat-open-7")?
                .unwrap()
                .background_color,
            None
        );
        let a11y = app.screen().accessibility(Some("id:chat-open-7"))?.unwrap();
        assert_eq!(
            a11y.name,
            "Review, Future Agent, All tests passed., Agent unavailable, Pinned, 2 minutes ago"
        );
        app.press("id:chat-search-open")?;
        app.type_text("id:chat-search", "future")?;
        app.wait_for(icon)?;
        app.press("Replace")?;
        app.wait_for(preview)?;
        assert!(
            !app.screen()
                .matches("id:chat-open-7 >> text:Future Agent")?
        );
        assert_eq!(app.screen().input_text("id:chat-search")?, Some("future"));
        // Grouped card insets and search list insets share the same horizontal edges.
        assert!(
            (app.screen().layout(age)?.unwrap().bounds.right().0 - time.right().0).abs() <= 1.0
        );
    }
    Ok(())
}

fn workspace_snapshot(id: u64) -> View {
    let mut reply = snapshot("future");
    if let View::Sessions {
        workspace_count,
        sessions,
        agents,
        ..
    } = &mut reply
    {
        *workspace_count = 3;
        if id != 1 {
            agents.clear();
            sessions[0].id = 6 + id;
            sessions[0].title = format!("Workspace {id} reply");
            sessions[0].agent_id = Some("other".into());
        }
    }
    reply
}

#[component]
fn WorkspaceFlow() -> impl IntoElement {
    let routes = signal(vec![Route::Home]);
    let chat = Chat::new(routes);
    let (tx, mut rx) = mpsc::channel(1);
    chat.commands.replace(Some(tx));
    chat.phase.set(Phase::Online);
    chat.refresh.replace(true);
    chat.flush_navigation();
    let requests = signal(0);
    let opened = signal(0);
    spawn(async move {
        let mut active = 1;
        let directory = |active| View::Workspaces {
            active,
            workspaces: (1..=3)
                .map(|id| {
                    let View::Sessions {
                        sessions,
                        truncated,
                        ..
                    } = workspace_snapshot(id)
                    else {
                        unreachable!()
                    };
                    Workspace {
                        id,
                        name: "Demo".into(),
                        icon: None,
                        sessions,
                        truncated,
                    }
                })
                .collect(),
            agent: Some("Future Agent".into()),
            agents: vec![AgentOption {
                id: "future".into(),
                name: "Future Agent".into(),
            }],
            capabilities: Capabilities::default(),
            more: false,
        };
        while let Some(command) = rx.recv().await {
            requests.update(|n| *n += 1);
            let reply = match command {
                Command::Workspaces {} => directory(active),
                Command::SelectWorkspace { workspace: 2 } => {
                    active = 2;
                    workspace_snapshot(active)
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
        .child(text(move || format!("Requests {}", requests.get())))
        .child(text(move || format!("Opened {}", opened.get())))
        .child(button().child(text("Refresh")).on_press(move || {
            chat.refresh.replace(true);
            chat.flush_navigation();
        }))
        .child(button().child(text("Reconnect")).on_press(move || {
            chat.reset_index();
            chat.refresh.replace(true);
            chat.flush_navigation();
        }))
}

fn conversation_reply_for(id: u64, title: &str, text: &str) -> View {
    View::Conversation {
        session: Session {
            id,
            title: title.into(),
            agent: "Future Agent".into(),
            agent_id: Some("future".into()),
            status: Status::Idle,
            writable: true,
            pinned: false,
            draft: false,
            updated_at_ms: None,
            last_message: None,
        },
        messages: vec![Message::Assistant {
            id: id * 10,
            text: text.into(),
            streaming: false,
        }],
        interaction: None,
        queued: Vec::new(),
        queue_paused: false,
        can_steer: false,
        steering_id: None,
        steer_interrupts: false,
        controls: Box::new(empty_controls()),
        has_more: false,
        truncated: false,
        capabilities: Capabilities::default(),
    }
}

fn directory_reply(active: u64) -> View {
    let sessions = |mut sessions: Vec<Session>, workspace_id: u64| {
        if workspace_id == 2 {
            sessions[0].id = 8;
            sessions[0].title = "Workspace 2 chat".into();
        }
        sessions
    };
    View::Workspaces {
        active,
        workspaces: vec![
            Workspace {
                id: 1,
                name: "Demo".into(),
                icon: None,
                sessions: match snapshot("future") {
                    View::Sessions { sessions, .. } => sessions,
                    _ => unreachable!(),
                },
                truncated: false,
            },
            Workspace {
                id: 2,
                name: "Studio".into(),
                icon: None,
                sessions: sessions(
                    match snapshot("future") {
                        View::Sessions { sessions, .. } => sessions,
                        _ => unreachable!(),
                    },
                    2,
                ),
                truncated: false,
            },
        ],
        agent: Some("Future Agent".into()),
        agents: Vec::new(),
        capabilities: Capabilities::default(),
        more: false,
    }
}

#[component]
fn OptimisticOpenHarness() -> impl IntoElement {
    let routes = signal(vec![Route::Home]);
    let chat = Chat::new(routes);
    chat.phase.set(Phase::Online);
    chat.active_workspace.set(1);
    chat.workspace.set("Demo".into());
    chat.apply(directory_reply(1), false);
    let (tx, mut rx) = mpsc::channel(8);
    chat.commands.replace(Some(tx));
    let (reply_tx, mut reply_rx) = tokio::sync::mpsc::unbounded_channel::<View>();
    let reply_tx_task = reply_tx.clone();
    let reply_tx_first = reply_tx.clone();
    let log = signal(Vec::<String>::new());
    spawn(async move {
        let mut active = 1;
        while let Some(command) = rx.recv().await {
            match command {
                Command::Open { session } => {
                    log.update(|l| l.push(format!("open:{session}")));
                }
                Command::Workspaces {} => {
                    log.update(|l| l.push("workspaces".into()));
                    let _ = reply_tx_task.send(directory_reply(active));
                }
                Command::SelectWorkspace { workspace } => {
                    active = workspace;
                    log.update(|l| l.push(format!("select:{workspace}")));
                    let View::Sessions {
                        workspace_count,
                        sessions,
                        truncated,
                        capabilities,
                        agent,
                        agents,
                        ..
                    } = snapshot("future")
                    else {
                        unreachable!()
                    };
                    let mut sessions = sessions;
                    if active == 2 {
                        sessions[0].id = 8;
                        sessions[0].title = "Workspace 2 chat".into();
                    }
                    let _ = reply_tx_task.send(View::Sessions {
                        workspace: if active == 2 { "Studio" } else { "Demo" }.into(),
                        workspace_count,
                        sessions,
                        truncated,
                        capabilities,
                        agent,
                        agents,
                    });
                }
                Command::List {} => {
                    log.update(|l| l.push("list".into()));
                    let _ = reply_tx_task.send(directory_reply(active));
                }
                other => panic!("unexpected command: {other:?}"),
            }
        }
    });
    spawn(async move {
        while let Some(view) = reply_rx.recv().await {
            batch(|| {
                chat.pending.set(false);
                chat.apply(view, false);
                chat.flush_navigation();
            });
        }
    });
    view()
        .flex_1()
        .child(nav_stack().w_full().flex_1().child(each(
            move || routes.get(),
            |route: &Route| *route,
            move |route, _| match route.get_untracked() {
                Route::Home => chat.home_page(routes),
                Route::Conversation(_) => chat.conversation_page(),
                _ => chat.home_page(routes),
            },
        )))
        .child(text(move || log.with(|l| format!("log:{}", l.join(",")))))
        .child(
            button()
                .test_id("deliver-7")
                .child(text("Deliver 7"))
                .on_press(move || {
                    let _ =
                        reply_tx_first.send(conversation_reply_for(7, "Review", "Loaded reply"));
                }),
        )
        .child(
            button()
                .test_id("deliver-8")
                .child(text("Deliver 8"))
                .on_press(move || {
                    let _ =
                        reply_tx.send(conversation_reply_for(8, "Workspace 2 chat", "Other reply"));
                }),
        )
        .child(
            button()
                .test_id("leave")
                .child(text("Leave"))
                .on_press(move || chat.leave_conversation()),
        )
}

fn start_optimistic_open() -> Headless {
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<OptimisticOpenHarness>());
    config.environment.color_scheme = ColorScheme::Light;
    config.environment.reduce_motion = true;
    config.viewport = Size::new(px(350.), px(844.));
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:chat-open-7").unwrap();
    app
}

#[component]
fn SessionListActionsFlow() -> impl IntoElement {
    let routes = signal(vec![Route::Home]);
    let chat = Chat::new(routes);
    chat.phase.set(Phase::Online);
    chat.apply(directory_reply(1), false);
    let (tx, mut rx) = mpsc::channel(4);
    chat.commands.replace(Some(tx));
    let log = signal(Vec::<String>::new());
    spawn(async move {
        while let Some(command) = rx.recv().await {
            let entry = match command {
                Command::Rename { session, title } => format!("rename:{session}:{title}"),
                Command::Pin { session, pinned } => format!("pin:{session}:{pinned}"),
                Command::Archive { session, archived } => format!("archive:{session}:{archived}"),
                Command::Delete { session } => format!("delete:{session}"),
                other => panic!("unexpected command: {other:?}"),
            };
            log.update(|l| l.push(entry));
            chat.pending.set(false);
        }
    });
    view()
        .flex_1()
        .child(nav_stack().w_full().flex_1().child(chat.home_page(routes)))
        .child(text(move || log.with(|l| l.join("|"))).test_id("sent"))
}

#[test]
fn session_rows_support_long_press_actions() -> Result<(), String> {
    use nsh_testing::DialogAnswer;
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<SessionListActionsFlow>());
    config.environment.reduce_motion = true;
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:chat-open-7")?;
    let select = |app: &mut Headless, id: &str| -> Result<(), String> {
        app.long_press("id:chat-open-7")?;
        app.wait_for(id)?;
        app.press(id)?;
        app.wait_for_gone(id, Duration::from_secs(2))
    };
    app.on_dialog(|_| DialogAnswer::TypeAndPress {
        text: "  Renamed  ".into(),
        button: "Rename".into(),
    });
    select(&mut app, "id:chat-session-rename")?;
    app.wait_for("text:rename:7:Renamed")?;
    select(&mut app, "id:chat-session-pin")?;
    app.wait_for("text:rename:7:Renamed|pin:7:false")?;
    app.on_dialog(|_| DialogAnswer::Press("Archive".into()));
    select(&mut app, "id:chat-session-archive")?;
    app.wait_for("text:rename:7:Renamed|pin:7:false|archive:7:true")?;
    app.on_dialog(|_| DialogAnswer::Press("Delete".into()));
    select(&mut app, "id:chat-session-delete")?;
    app.wait_for("text:rename:7:Renamed|pin:7:false|archive:7:true|delete:7")?;
    Ok(())
}

#[test]
fn tapping_session_enters_page_immediately_before_open_reply() -> Result<(), String> {
    let mut app = start_optimistic_open();
    app.press("id:chat-open-7")?;
    // The conversation page is mounted before `Open` receives a response.
    app.wait_for("id:chat-timeline")?;
    app.wait_for("id:chat-conversation-loading")?;
    app.wait_for("Loading conversation…")?;
    assert_eq!(app.screen().count("id:chat-conversation-loading")?, 1);
    assert!(!app.shows("Send a message to start this session."));
    app.wait_for("text:log:open:7")?;
    assert!(app.shows("Review"));
    assert!(!app.shows("Loaded reply"));

    app.press("id:deliver-7")?;
    app.wait_for("Loaded reply")?;
    assert!(!app.shows("Loading conversation…"));
    assert!(!app.screen().matches("id:chat-conversation-loading")?);
    Ok(())
}

#[test]
fn leaving_optimistically_opened_page_ignores_late_conversation_reply() -> Result<(), String> {
    let mut app = start_optimistic_open();
    app.press("id:chat-open-7")?;
    app.wait_for("id:chat-timeline")?;
    // Pop back before the Open reply arrives.
    app.press("id:leave")?;
    app.wait_for("id:chat-open-7")?;
    // Late reply for session 7 must not push the conversation route again.
    app.press("id:deliver-7")?;
    // The post-leave directory refresh completes and keeps us on the index.
    app.wait_for("text:log:open:7,workspaces")?;
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        app.screen().matches("id:chat-open-7")?,
        "{:?}",
        app.screen().texts()
    );
    assert!(!app.screen().matches("id:chat-timeline")?);
    assert!(!app.shows("Loading conversation…"));
    Ok(())
}

#[test]
fn cross_workspace_session_opens_immediately_then_switches_workspace() -> Result<(), String> {
    let mut app = start_optimistic_open();
    app.press("id:workspace-2")?;
    app.wait_for("id:chat-open-8")?;
    app.press("id:chat-open-8")?;
    app.wait_for("id:chat-timeline")?;
    app.wait_for("Workspace 2 chat")?;
    // Daemon requires Workspaces -> SelectWorkspace before Open on another group.
    app.wait_for("text:log:workspaces,select:2,open:8")?;
    app.press("id:deliver-8")?;
    app.wait_for("Other reply")?;
    app.wait_for("text:Studio · Future Agent")?;
    Ok(())
}

#[test]
fn workspace_disclosures_are_seeded_once_and_survive_refresh_and_reconnect() -> Result<(), String> {
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<WorkspaceFlow>());
    config.environment.color_scheme = ColorScheme::Dark;
    config.environment.reduce_motion = true;
    let mut app = Headless::start(config).unwrap();
    // Only the active workspace starts expanded on the phone.
    app.wait_for("id:chat-open-7 >> id:chat-agent-icon")?;
    assert!(!app.screen().matches("id:chat-open-8")?);
    assert!(!app.screen().matches("id:chat-open-9")?);
    assert!(app.screen().enabled("id:chat-new")?);
    app.press("id:workspace-3")?;
    app.wait_for("id:chat-open-9 >> id:chat-agent-icon")?;
    app.press("id:workspace-1")?;
    app.wait_for_gone("id:chat-open-7", Duration::from_secs(2))?;
    app.wait_for("id:chat-open-9")?;
    for action in ["Refresh", "Reconnect"] {
        app.press(action)?;
        app.wait_for("id:chat-open-9")?;
        app.wait_for("role:button[Demo, 1 session]")?;
        assert!(!app.screen().matches("id:chat-open-7")?);
        assert!(!app.screen().matches("id:chat-open-8")?);
    }
    app.press("id:chat-search-open")?;
    app.wait_for("id:chat-open-7")?;
    // Search spans all workspaces, even collapsed ones.
    app.wait_for("id:chat-open-9")?;
    app.type_text("id:chat-search", "Review")?;
    app.wait_for_gone("id:chat-open-9", Duration::from_secs(2))?;
    app.wait_for("id:chat-open-7")?;
    app.press("id:chat-search-cancel")?;
    app.wait_for("id:chat-open-9")?;
    assert!(!app.screen().matches("id:chat-open-7")?);
    app.press("id:workspace-3")?;
    app.wait_for_gone("id:chat-open-9", Duration::from_secs(2))?;
    app.press("id:workspace-1")?;
    app.wait_for("id:chat-open-7")
}

#[test]
fn all_workspace_pages_are_ready_before_expansion_and_switch_only_when_opened() -> Result<(), String>
{
    let mut app = Headless::start(EngineConfig::new(
        nsh_testing::windowed_root::<WorkspaceFlow>(),
    ))
    .unwrap();
    app.wait_for("id:chat-open-7")?;
    app.wait_for("id:workspace-2")?;
    assert!(!app.screen().matches("id:chat-open-8")?);
    app.press("id:workspace-2")?;
    app.wait_for("id:chat-open-8 >> text:Workspace 2 reply")?;
    assert!(!app.shows("Loading sessions…"));
    assert!(app.screen().selected("id:workspace-1")?);
    assert!(!app.screen().selected("id:workspace-2")?);
    assert!(app.screen().enabled("id:chat-new")?);
    app.wait_for("id:chat-open-8 >> id:chat-agent-icon")?;
    assert!(
        app.shows("Requests 1"),
        "Expanding must not send another request"
    );
    assert!(!app.screen().matches("id:chat-error")?);
    assert_eq!(app.screen().count("id:chat-open-8")?, 1);
    let bounds = |s| app.screen().layout(s).unwrap().unwrap().bounds;
    assert!(bounds("id:workspace-2").bottom() <= bounds("id:chat-open-8").origin.y);
    app.press("id:chat-open-8")?;
    app.wait_for("Opened 8")
}

#[component]
fn PreviewList() -> impl IntoElement {
    let routes = signal(vec![Route::Home]);
    let chat = Chat::new(routes);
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
    chat.workspace_expanded.set(HashSet::from([1]));
    chat.workspaces.set(vec![Workspace {
        id: 1,
        name: "Demo".into(),
        icon: None,
        sessions: vec![],
        truncated: false,
    }]);
    chat.apply(list(1, "Demo"), false);
    let return_to_list = move || {
        let session = chat
            .workspaces
            .with_untracked(|items| items[0].sessions[0].clone());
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
        let mut app = Headless::start(EngineConfig::new(
            nsh_testing::windowed_root::<PreviewList>(),
        ))
        .unwrap();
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
    let row = app.screen().layout("id:chat-open-7")?.unwrap().bounds;
    assert_eq!(
        updated.right(),
        row.right() - px(18.),
        "{updated:?}, {row:?}"
    );
    assert_eq!(app.screen().layout(time)?.unwrap().bounds, age);
    app.press("Update preview")?;
    app.wait_for("id:chat-open-7 >> text:No preview available")?;
    assert!(
        !app.screen()
            .matches("id:chat-open-7 >> text:Future Agent")?
    );
    app.wait_for("role:button[Review, Future Agent, Agent unavailable, Pinned, 2 minutes ago]")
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
        let divider = bounds("id:chat-session-divider >> nth=0");
        let preview = bounds("id:chat-open-1 >> id:chat-last-message");
        assert_eq!(
            divider.origin.x,
            bounds("id:chat-open-1 >> id:chat-agent-icon").right() + px(14.)
        );
        assert_eq!(divider.origin.x, preview.origin.x);
        assert_eq!(divider.right(), preview.right());
        assert_eq!(divider.right(), first.right() - px(18.));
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
    assert!(bounds("text:Demo").origin.x < bounds("text:Review").origin.x);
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
    app.wait_for("role:button[Demo, 96 sessions]")?;
    assert!(!app.screen().matches("id:chat-open-1")?);
    app.press("id:workspace-1")?;
    app.wait_for("id:chat-open-1")?;
    app.press("Empty")?;
    app.wait_for("role:button[Demo, 0 sessions]")?;
    app.wait_for("No sessions yet")
}

#[test]
fn partial_session_counts_stay_spoken_and_survive_search() -> Result<(), String> {
    let mut app = start(ColorScheme::Dark, 1.5);
    app.press("id:fixture-switch")?;
    app.wait_for("role:button[A very long folder name for a narrow phone, Showing 1 session]")?;
    let name = app
        .screen()
        .layout("id:workspace-1 >> text:/A very long folder/")?
        .unwrap();
    assert!(!name.clipped);
    assert!(
        !app.screen()
            .matches("id:workspace-1 >> text:Showing 1 session")?
    );
    app.press("id:workspace-1")?;
    app.press("id:chat-search-open")?;
    app.wait_for("Recent sessions only")?;
    app.wait_for("id:chat-open-7")?;
    app.press("id:chat-search-cancel")?;
    app.wait_for("role:button[A very long folder name for a narrow phone, Showing 1 session]")?;
    assert!(!app.screen().matches("id:chat-open-7")?);
    app.press("Replace")?;
    let label = app
        .screen()
        .accessibility(Some("id:workspace-1"))?
        .unwrap()
        .name;
    assert!(label.ends_with("1 session"), "{label}");
    Ok(())
}

#[test]
fn search_opens_in_the_header_and_clears_or_cancels() -> Result<(), String> {
    let mut app = start(ColorScheme::Light, 1.);
    app.wait_for("id:chat-open-7")?;
    assert!(!app.screen().matches("id:chat-search")?);
    let search = app.screen().layout("id:chat-search-open")?.unwrap().bounds;
    let add = app.screen().layout("id:chat-new")?.unwrap().bounds;
    let list = app.screen().layout("id:chat-sessions")?.unwrap().bounds;
    assert!(search.right() <= add.origin.x && search.origin.x > px(175.));
    assert_eq!(list.size.width, px(350.));
    assert!(add.origin.y < list.origin.y && add.size.height >= px(44.));
    app.wait_for("id:workspace-2 >> text:Studio")?;
    app.press("role:button[Search all sessions]")?;
    assert!(!app.screen().matches("id:chat-folders")?);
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
    assert!(!app.screen().matches("id:chat-new")?);
    app.press_key("z")?;
    app.wait_for("No matching sessions")?;
    assert_eq!(app.screen().input_text("id:chat-search")?, Some("z"));
    let clear = app.screen().layout("id:chat-search-clear")?.unwrap().bounds;
    assert!(clear.right() < bar.right() && clear.size.width >= px(44.));
    assert_eq!(
        app.screen().layout("id:chat-search-bar")?.unwrap().bounds,
        bar
    );
    app.press("id:chat-search-clear")?;
    app.wait_for("id:chat-open-7")?;
    app.press_key("r")?;
    assert_eq!(app.screen().input_text("id:chat-search")?, Some("r"));
    app.type_text("id:chat-search", "EV")?;
    app.wait_for("id:chat-open-7")?;
    app.press("id:chat-search-cancel")?;
    app.wait_for("id:workspace-1")?;
    let status = app
        .screen()
        .layout("id:chat-online-status")?
        .unwrap()
        .bounds;
    let group = app.screen().layout("id:workspace-1")?.unwrap().bounds;
    assert_eq!(status.origin.x, px(18.));
    assert_eq!(group.origin.x, px(0.));
    assert_eq!(group.right(), px(350.));
    app.press("id:chat-search-open")?;
    assert_eq!(app.screen().input_text("id:chat-search")?, Some(""));
    app.press_key("escape")?;
    app.wait_for("id:chat-search-open")?;
    app.press("id:workspace-2")?;
    app.wait_for("id:workspace-empty-2")
}

#[test]
fn search_spans_all_workspaces_and_groups_results_by_workspace() -> Result<(), String> {
    let mut app = start_optimistic_open();
    app.press("id:chat-search-open")?;
    // Empty query lists every workspace's sessions grouped under workspace headers.
    app.wait_for("id:chat-open-7")?;
    app.wait_for("id:chat-open-8")?;
    app.wait_for("id:chat-search-groups")?;
    assert!(!app.screen().matches("id:chat-folders")?);
    app.wait_for("id:search-group-1 >> text:Demo")?;
    app.wait_for("id:search-group-2 >> text:Studio")?;
    app.wait_for("text:2 matching sessions · 2 workspaces")?;

    let bounds = |s| app.screen().layout(s).unwrap().unwrap().bounds;
    let demo_group = bounds("id:search-group-1");
    let studio_group = bounds("id:search-group-2");
    assert!(demo_group.origin.y <= bounds("id:chat-open-7").origin.y);
    assert!(bounds("id:chat-open-7").bottom() <= demo_group.bottom() + px(1.));
    assert!(demo_group.bottom() <= studio_group.origin.y);
    assert!(bounds("id:chat-open-8").bottom() <= studio_group.bottom() + px(1.));

    // Workspace name matches its sessions too; groups without matches disappear.
    app.type_text("id:chat-search", "Workspace 2")?;
    app.wait_for_gone("id:search-group-1", Duration::from_secs(2))?;
    app.wait_for("id:search-group-2")?;
    app.wait_for("text:1 matching session · 1 workspace")?;
    app.wait_for("id:chat-open-8")?;
    assert!(!app.screen().matches("id:chat-open-7")?);

    app.press("id:chat-open-8")?;
    app.wait_for("id:chat-timeline")?;
    app.wait_for("text:log:workspaces,select:2,open:8")?;
    app.press("id:deliver-8")?;
    app.wait_for("Other reply")?;
    Ok(())
}

#[test]
fn chinese_search_has_named_actions_and_a_reversible_empty_state() -> Result<(), String> {
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<Fixture>());
    config.environment.locale = Locale::parse("zh-CN").unwrap();
    config.environment.locale_settings.languages =
        nsh_core::platform::Languages::one(config.environment.locale);
    config.environment.color_scheme = ColorScheme::Dark;
    config.environment.reduce_motion = true;
    config.viewport = Size::new(px(320.), px(640.));
    let mut app = Headless::start(config).unwrap();
    app.wait_for("role:button[Demo，1 个会话]")?;
    app.wait_for("role:button[Studio，0 个会话]")?;
    app.wait_for("role:button[新建会话]")?;
    app.press("role:button[搜索全部会话]")?;
    app.type_text("id:chat-search", "不存在")?;
    app.wait_for("没有匹配的会话")?;
    app.compose("id:chat-search", "pin")?;
    app.press("id:chat-search-clear")?;
    app.wait_for("id:chat-open-7")?;
    app.press_key("r")?;
    assert_eq!(app.screen().input_text("id:chat-search")?, Some("r"));
    app.press("role:button[取消]")?;
    app.wait_for("id:chat-open-7 >> text:2m")?;
    app.wait_for(
        "role:button[Review, Future Agent, All tests passed., 智能体不可用, 已置顶, 2 分钟前]",
    )
}

fn draft_reply(id: u64, name: &str, kind: &str) -> View {
    View::Conversation {
        session: Session {
            id,
            title: "New Session".into(),
            agent: name.into(),
            agent_id: Some(kind.into()),
            status: Status::Idle,
            writable: true,
            pinned: false,
            updated_at_ms: None,
            last_message: None,
            draft: true,
        },
        messages: vec![],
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
    }
}

fn sent_reply(id: u64, name: &str, kind: &str, text: &str) -> View {
    View::Conversation {
        session: Session {
            id,
            title: "Hello".into(),
            agent: name.into(),
            agent_id: Some(kind.into()),
            status: Status::Running,
            writable: true,
            pinned: false,
            updated_at_ms: None,
            last_message: None,
            draft: false,
        },
        messages: vec![Message::User {
            id: 1,
            text: text.into(),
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
    }
}

#[component]
fn DraftFlow() -> impl IntoElement {
    let routes = signal(vec![Route::Home]);
    let chat = Chat::new(routes);
    let workspaces = vec![
        Workspace {
            id: 1,
            name: "Demo".into(),
            icon: None,
            sessions: Vec::new(),
            truncated: false,
        },
        Workspace {
            id: 2,
            name: "Studio".into(),
            icon: None,
            sessions: Vec::new(),
            truncated: false,
        },
    ];
    chat.workspaces.set(workspaces.clone());
    chat.apply(
        View::Workspaces {
            active: 1,
            workspaces,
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
            capabilities: Capabilities::default(),
            more: false,
        },
        false,
    );
    let fail_next = signal(false);
    let next_id = signal(100_u64);
    let active = signal(1_u64);
    let log = signal(String::new());
    let (tx, mut rx) = mpsc::channel(1);
    chat.commands.replace(Some(tx));
    spawn(async move {
        while let Some(command) = rx.recv().await {
            let (view, sent) = match command {
                Command::New { agent, workspace } => {
                    let target = workspace.unwrap_or_else(|| active.get_untracked());
                    log.set(format!(
                        "new:{}:{}",
                        agent.clone().unwrap_or_default(),
                        target
                    ));
                    if fail_next.get_untracked() && target == 2 {
                        fail_next.set(false);
                        (
                            View::Error {
                                reason: Problem::Missing,
                            },
                            false,
                        )
                    } else {
                        let kind = agent.unwrap_or_else(|| "future".into());
                        let name = if kind == "other" {
                            "Other Agent"
                        } else {
                            "Future Agent"
                        };
                        active.set(target);
                        let id = next_id.get_untracked();
                        next_id.set(id + 1);
                        (draft_reply(id, name, &kind), false)
                    }
                }
                Command::Send { session, text, .. } => {
                    log.set(format!("send:{session}:{text}"));
                    let (name, kind) = chat.current.with(|s| {
                        s.as_ref()
                            .map(|s| (s.agent.clone(), s.agent_id.clone().unwrap_or_default()))
                            .unwrap_or_default()
                    });
                    (sent_reply(session, &name, &kind, &text), true)
                }
                other => panic!("unexpected command: {other:?}"),
            };
            batch(|| {
                chat.pending.set(false);
                chat.apply(view, sent);
                chat.flush_navigation();
            });
        }
    });
    let active_label = move || format!("active {}", chat.active_workspace.get());
    view()
        .flex_1()
        .child(nav_stack().flex_1().w_full().child(each(
            move || routes.get(),
            crate::route_key,
            move |route, _| match route.get_untracked() {
                Route::Home => chat.home_page(routes),
                Route::Conversation(_) => chat.conversation_page(),
                Route::Devices => chat.devices_page(),
            },
        )))
        .child(text(active_label).test_id("draft-active"))
        .child(text(move || log.get()).test_id("draft-log"))
        .child(button().child(text("Fail Studio")).on_press(move || {
            fail_next.set(true);
        }))
        .child(button().child(text("Many folders")).on_press(move || {
            chat.workspaces.set(
                (1..=12)
                    .map(|id| Workspace {
                        id,
                        name: format!("Folder {id}"),
                        icon: None,
                        sessions: Vec::new(),
                        truncated: false,
                    })
                    .collect(),
            );
            chat.active_workspace.set(1);
            chat.workspace.set("Folder 1".into());
        }))
}

fn start_draft() -> Headless {
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<DraftFlow>());
    config.environment.color_scheme = ColorScheme::Light;
    config.environment.reduce_motion = true;
    config.viewport = Size::new(px(390.), px(844.));
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:chat-new").unwrap();
    app
}

#[test]
fn new_session_opens_draft_chat_and_switches_workspace_and_agent_preserving_text()
-> Result<(), String> {
    let mut app = start_draft();
    app.press("id:chat-new")?;
    app.wait_for("id:chat-options-pill")?;
    assert!(!app.screen().matches("id:chat-workspace-pill")?);
    app.wait_for("text:Start a chat with Future Agent")?;
    app.wait_for("text:Demo · Future Agent")?;
    assert_eq!(
        app.screen()
            .accessibility(Some("id:chat-options-pill"))?
            .unwrap()
            .name,
        "Chat options: Future Agent"
    );
    assert!(app.screen().matches("id:chat-composer")?);

    app.type_text("id:chat-input", "draft text")?;
    assert_eq!(
        app.screen().input_text("id:chat-input")?,
        Some("draft text")
    );
    let input_node = app.screen().id("id:chat-input")?;

    // Workspace lives in the header subtitle and the first Chat options row.
    app.press("id:chat-options-pill")?;
    app.wait_for("id:chat-options-home")?;
    app.wait_for("id:chat-options-workspace >> text:Demo")?;
    app.press("id:chat-options-workspace")?;
    app.wait_for("id:chat-options-workspaces")?;
    assert_eq!(
        app.screen()
            .accessibility_state("id:chat-draft-workspace-1")?
            .checked,
        Some(nsh_core::Checked::True)
    );
    app.press("id:chat-draft-workspace-2")?;
    app.wait_for_gone("id:chat-options-sheet", Duration::from_secs(2))?;
    app.wait_for("text:Studio · Future Agent")?;
    app.wait_for("active 2")?;
    assert_eq!(
        app.screen().input_text("id:chat-input")?,
        Some("draft text")
    );
    assert_eq!(
        app.screen().id("id:chat-input")?,
        input_node,
        "switching workspace must not remount the draft chat page"
    );

    // The options pill opens Chat options; its Agent row opens the agent page.
    app.press("id:chat-options-pill")?;
    app.wait_for("id:chat-options-home")?;
    app.press("id:chat-options-agent")?;
    app.wait_for("id:chat-options-agents")?;
    app.press("id:chat-draft-agent-other")?;
    app.wait_for_gone("id:chat-options-sheet", Duration::from_secs(2))?;
    app.wait_for("id:chat-options-pill >> text:Other Agent")?;
    app.wait_for("text:Studio · Other Agent")?;
    app.wait_for("text:Start a chat with Other Agent")?;
    assert_eq!(
        app.screen().input_text("id:chat-input")?,
        Some("draft text")
    );
    assert_eq!(
        app.screen().id("id:chat-input")?,
        input_node,
        "switching agent must not remount the draft chat page"
    );

    // Sending the first message leaves the draft state, so the draft pill disappears.
    app.press("id:chat-send")?;
    app.wait_for_gone("id:chat-options-pill", Duration::from_secs(2))?;
    app.wait_for("text:draft text")?;
    app.wait_for("text:send:102:draft text")?;
    Ok(())
}

#[test]
fn draft_workspace_switch_error_keeps_current_workspace_and_draft() -> Result<(), String> {
    let mut app = start_draft();
    app.press("Fail Studio")?;
    app.press("id:chat-new")?;
    app.wait_for("id:chat-options-pill")?;
    app.wait_for("text:Demo · Future Agent")?;
    app.type_text("id:chat-input", "keep me")?;

    app.press("id:chat-options-pill")?;
    app.wait_for("id:chat-options-home")?;
    app.press("id:chat-options-workspace")?;
    app.wait_for("id:chat-draft-workspace-2")?;
    app.press("id:chat-draft-workspace-2")?;
    app.wait_for("Workspace unavailable. Choose another workspace.")?;
    app.wait_for("active 1")?;
    app.wait_for("text:Demo · Future Agent")?;
    assert_eq!(app.screen().input_text("id:chat-input")?, Some("keep me"));

    // The next attempt succeeds and switches the active workspace.
    app.press("id:chat-options-pill")?;
    app.wait_for("id:chat-options-home")?;
    app.press("id:chat-options-workspace")?;
    app.wait_for("id:chat-draft-workspace-2")?;
    app.press("id:chat-draft-workspace-2")?;
    app.wait_for("text:Studio · Future Agent")?;
    app.wait_for("active 2")?;
    assert_eq!(app.screen().input_text("id:chat-input")?, Some("keep me"));
    Ok(())
}

#[test]
fn draft_workspace_picker_supports_many_workspaces_with_search() -> Result<(), String> {
    let mut app = start_draft();
    app.press("Many folders")?;
    app.press("id:chat-new")?;
    app.wait_for("id:chat-options-pill")?;
    app.wait_for("text:Folder 1 · Future Agent")?;

    app.press("id:chat-options-pill")?;
    app.wait_for("id:chat-options-home")?;
    app.press("id:chat-options-workspace")?;
    app.wait_for("id:chat-options-workspaces")?;
    app.wait_for("id:chat-draft-workspace-search")?;
    assert_eq!(
        app.screen()
            .accessibility_state("id:chat-draft-workspace-1")?
            .checked,
        Some(nsh_core::Checked::True)
    );
    app.type_text("id:chat-draft-workspace-search", "11")?;
    app.wait_for("id:chat-draft-workspace-11")?;
    assert!(!app.screen().matches("id:chat-draft-workspace-2")?);
    app.press("id:chat-draft-workspace-11")?;
    app.wait_for_gone("id:chat-options-sheet", Duration::from_secs(2))?;
    app.wait_for("text:Folder 11 · Future Agent")?;
    app.wait_for("active 11")?;
    Ok(())
}

#[test]
fn draft_pills_and_option_pages_fit_narrow_dark_zh_large_type() -> Result<(), String> {
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<DraftFlow>());
    config.environment.color_scheme = ColorScheme::Dark;
    config.environment.locale = Locale::parse("zh-CN").unwrap();
    config.environment.locale_settings.languages =
        nsh_core::platform::Languages::one(config.environment.locale);
    config.environment.font_scale = 1.6;
    config.environment.reduce_motion = true;
    config.viewport = Size::new(px(320.), px(640.));
    let mut app = Headless::start(config).map_err(|e| e.to_string())?;
    app.wait_for("id:chat-new")?;
    app.press("id:chat-new")?;
    app.wait_for("text:与 Future Agent 开始聊天")?;
    let pill = app.screen().layout("id:chat-options-pill")?.unwrap();
    assert!(!pill.clipped, "options pill must not clip: {pill:?}");
    assert!(pill.bounds.size.height >= px(44.));
    app.press("id:chat-options-pill")?;
    app.wait_for("id:chat-options-home")?;
    app.press("id:chat-options-workspace")?;
    app.wait_for("id:chat-draft-workspace-2")?;
    let option = app.screen().layout("id:chat-draft-workspace-2")?.unwrap();
    assert!(
        !option.clipped,
        "workspace option must not clip: {option:?}"
    );
    assert!(option.bounds.size.height >= px(48.));
    app.press("id:chat-options-back")?;
    app.wait_for("id:chat-options-home")?;
    app.press("id:chat-options-agent")?;
    app.wait_for("id:chat-draft-agent-other")?;
    let agent = app.screen().layout("id:chat-draft-agent-other")?.unwrap();
    assert!(!agent.clipped, "agent option must not clip: {agent:?}");
    assert!(agent.bounds.size.height >= px(48.));
    app.press("id:chat-sheet-done")?;
    app.wait_for_gone("id:chat-options-sheet", Duration::from_secs(2))?;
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

#[test]
fn android_directory_and_search_stay_below_the_status_bar() -> Result<(), String> {
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<Fixture>());
    config.environment.os = nsh_core::platform::Os::Android;
    config.environment.color_scheme = ColorScheme::Dark;
    config.environment.safe_area.top = px(32.);
    config.environment.safe_area.bottom = px(24.);
    config.environment.reduce_motion = true;
    config.viewport = Size::new(px(360.), px(780.));
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:chat-online-status")?;
    let hero = app
        .screen()
        .layout("id:chat-online-status")?
        .unwrap()
        .bounds;
    for selector in ["id:chat-search-open", "id:chat-new"] {
        let button = app.screen().layout(selector)?.unwrap();
        assert!(
            !button.clipped && button.bounds.origin.y >= px(32.),
            "{selector}: {:?}",
            button.bounds
        );
        assert!(button.bounds.size.width >= px(48.) && button.bounds.size.height >= px(48.));
        assert!(button.bounds.bottom() <= hero.origin.y);
    }
    app.press("id:chat-search-open")?;
    app.type_text("id:chat-search", "Review")?;
    app.wait_for("id:chat-open-7")?;
    assert_eq!(
        app.screen()
            .layout("id:chat-online-status")?
            .unwrap()
            .bounds,
        hero
    );
    app.back()?;
    app.wait_for("id:chat-search-open")
}

#[test]
fn online_status_card_shows_connection_and_keeps_search_viewport_stable() -> Result<(), String> {
    let mut app = start(ColorScheme::Light, 1.);
    app.wait_for("id:chat-online-status")?;
    assert!(
        app.screen()
            .matches("id:chat-online-status >> text:Desktop")?
    );
    let browse_list = app.screen().layout("id:chat-sessions")?.unwrap().bounds;

    app.press("id:chat-search-open")?;
    assert_eq!(
        app.screen().layout("id:chat-sessions")?.unwrap().bounds,
        browse_list
    );
    app.type_text("id:chat-search", "Review")?;
    app.wait_for("id:chat-open-7")?;
    app.press("id:chat-search-cancel")?;
    app.wait_for("id:chat-online-status")
}

#[test]
fn empty_workspace_new_session_opens_draft_for_one_or_many_agents() -> Result<(), String> {
    let mut app = start(ColorScheme::Light, 1.);
    app.press("Empty")?;
    app.wait_for("id:chat-new-empty")?;
    app.press("id:chat-new-empty")?;
    app.wait_for("Created default")?;

    // A single agent still starts the same draft flow; the agent picker stays available.
    let mut app = start(ColorScheme::Light, 1.);
    app.press("One")?;
    app.press("Empty")?;
    app.wait_for("id:chat-new-empty")?;
    app.press("id:chat-new-empty")?;
    app.wait_for("Created default")?;

    // Single folder and single agent behaves identically.
    let mut app = start(ColorScheme::Light, 1.);
    app.press("Single folder")?;
    app.press("One")?;
    app.press("Empty")?;
    app.wait_for("id:chat-new-empty")?;
    app.press("id:chat-new-empty")?;
    app.wait_for("Created default")?;

    // Clearing a no-match search returns to the empty active workspace.
    let mut app = start(ColorScheme::Light, 1.);
    app.press("Empty")?;
    app.press("id:chat-search-open")?;
    app.type_text("id:chat-search", "missing")?;
    app.wait_for("No matching sessions")?;
    assert!(!app.screen().matches("id:chat-new-empty")?);
    app.press("id:chat-empty-search-clear")?;
    app.wait_for("id:chat-new-empty")?;
    assert!(!app.screen().matches("id:chat-search")?);
    Ok(())
}

#[test]
fn empty_directory_shows_folder_guidance_and_desktop_switch_action() -> Result<(), String> {
    #[component]
    fn EmptyDirectoryFixture() -> impl IntoElement {
        let routes = signal(vec![Route::Home]);
        let chat = Chat::new(routes);
        chat.phase.set(Phase::Online);
        chat.pending.set(true);
        view()
            .flex_1()
            .child(nav_stack().w_full().flex_1().child(chat.home_page(routes)))
            .child(
                button()
                    .on_press(move || {
                        // An empty directory is different from a workspace with zero sessions.
                        chat.pending.set(false);
                    })
                    .child(text("Finish loading")),
            )
            .child(when(
                move || routes.with(|r| r.last() == Some(&Route::Devices)),
                || text("Opened desktops"),
            ))
    }
    let mut app = Headless::start(EngineConfig::new(nsh_testing::windowed_root::<
        EmptyDirectoryFixture,
    >()))
    .map_err(|e| e.to_string())?;
    app.wait_for("id:chat-online-status")?;
    app.wait_for("id:chat-directory-loading")?;
    assert!(!app.shows("No workspaces yet"));
    app.press("Finish loading")?;
    app.wait_for("Open a folder in the desktop app to see it here.")?;
    assert!(!app.screen().matches("id:chat-new-empty")?);
    assert!(!app.screen().matches("id:chat-directory-loading")?);
    app.press("id:chat-empty-desktops")?;
    app.wait_for("Opened desktops")
}

#[test]
fn empty_workspace_new_session_button_fits_dark_narrow_large_type() -> Result<(), String> {
    #[component]
    fn NarrowEmptyFixture() -> impl IntoElement {
        let routes = signal(vec![Route::Home]);
        let chat = Chat::new(routes);
        chat.active_workspace.set(1);
        chat.workspace_expanded.set(HashSet::from([1]));
        chat.workspaces.set(vec![Workspace {
            id: 1,
            name: "Demo".into(),
            icon: None,
            sessions: vec![],
            truncated: false,
        }]);
        let mut snap = snapshot("future");
        if let View::Sessions { sessions, .. } = &mut snap {
            sessions.clear();
        }
        chat.apply(snap, false);
        chat.phase.set(Phase::Online);
        view()
            .flex_1()
            .child(nav_stack().w_full().flex_1().child(chat.home_page(routes)))
    }
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<NarrowEmptyFixture>());
    config.environment.color_scheme = ColorScheme::Dark;
    config.environment.locale = Locale::parse("zh-CN").unwrap();
    config.environment.locale_settings.languages =
        nsh_core::platform::Languages::one(config.environment.locale);
    config.environment.font_scale = 1.6;
    config.environment.reduce_motion = true;
    config.viewport = Size::new(px(320.), px(640.));
    let mut app = Headless::start(config).map_err(|e| e.to_string())?;
    app.wait_for("id:chat-new-empty")?;
    let button = app.screen().layout("id:chat-new-empty")?.unwrap();
    assert!(!button.clipped, "empty CTA must not clip: {button:?}");
    assert!(button.bounds.size.width >= px(200.));
    assert!(button.bounds.size.height >= px(48.));
    assert!(app.screen().enabled("id:chat-new-empty")?);
    Ok(())
}

#[component]
fn BundledIconFixture() -> impl IntoElement {
    let routes = signal(vec![Route::Home]);
    let chat = Chat::new(routes);
    chat.phase.set(Phase::Online);
    chat.workspace.set("Demo".into());
    chat.active_workspace.set(1);
    chat.workspace_expanded.set(HashSet::from([1]));
    let mut agents: Vec<AgentOption> = peno_provider_icons::PROVIDER_IDS
        .iter()
        .map(|id| AgentOption {
            id: (*id).to_owned(),
            name: i18n::provider_display_name(id),
        })
        .collect();
    agents.push(AgentOption {
        id: "future".into(),
        name: "Future Agent".into(),
    });
    let sessions: Vec<Session> = peno_provider_icons::PROVIDER_IDS
        .iter()
        .enumerate()
        .map(|(index, id)| Session {
            id: index as u64 + 1,
            title: format!("Session {id}"),
            agent: i18n::provider_display_name(id),
            agent_id: Some((*id).to_owned()),
            last_message: None,
            status: Status::Idle,
            writable: index % 2 == 0,
            pinned: false,
            draft: false,
            updated_at_ms: None,
        })
        .collect();
    chat.workspaces.set(vec![Workspace {
        id: 1,
        name: "Demo".into(),
        icon: None,
        sessions,
        truncated: false,
    }]);
    chat.agents.set(agents);
    view()
        .flex_1()
        .child(nav_stack().w_full().flex_1().child(chat.home_page(routes)))
}

#[test]
fn bundled_icons_render_for_all_known_agents_in_rows_and_new_session_picker() -> Result<(), String>
{
    for scheme in [ColorScheme::Light, ColorScheme::Dark] {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<BundledIconFixture>());
        config.environment.color_scheme = scheme;
        config.environment.reduce_motion = true;
        config.viewport = Size::new(px(390.), px(844.));
        let mut app = Headless::start(config).map_err(|e| e.to_string())?;

        for (index, _) in peno_provider_icons::PROVIDER_IDS.iter().enumerate() {
            let session_id = index + 1;
            app.wait_for(&format!("id:chat-open-{session_id} >> id:chat-agent-svg"))?;
        }
    }
    Ok(())
}

#[component]
fn BundledDraftFixture() -> impl IntoElement {
    let routes = signal(vec![Route::Home, Route::Conversation(1)]);
    let chat = Chat::new(routes);
    chat.phase.set(Phase::Online);
    chat.workspace.set("Demo".into());
    chat.active_workspace.set(1);
    let mut agents: Vec<AgentOption> = peno_provider_icons::PROVIDER_IDS
        .iter()
        .map(|id| AgentOption {
            id: (*id).to_owned(),
            name: i18n::provider_display_name(id),
        })
        .collect();
    agents.push(AgentOption {
        id: "future".into(),
        name: "Future Agent".into(),
    });
    chat.agents.set(agents);
    let first = peno_provider_icons::PROVIDER_IDS[0];
    chat.current.set(Some(Session {
        id: 1,
        title: "New Session".into(),
        agent: i18n::provider_display_name(first),
        agent_id: Some(first.to_owned()),
        status: Status::Idle,
        writable: true,
        pinned: false,
        draft: true,
        updated_at_ms: None,
        last_message: None,
    }));
    view()
        .flex_1()
        .child(nav_stack().flex_1().w_full().child(each(
            move || routes.get(),
            crate::route_key,
            move |route, _| match route.get_untracked() {
                Route::Conversation(_) => chat.conversation_page(),
                _ => chat.home_page(routes),
            },
        )))
}

#[test]
fn bundled_icons_render_for_all_known_agents_in_draft_agent_picker() -> Result<(), String> {
    for scheme in [ColorScheme::Light, ColorScheme::Dark] {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<BundledDraftFixture>());
        config.environment.color_scheme = scheme;
        config.environment.reduce_motion = true;
        config.viewport = Size::new(px(390.), px(844.));
        let mut app = Headless::start(config).map_err(|e| e.to_string())?;
        app.wait_for("id:chat-options-pill")?;
        app.press("id:chat-options-pill")?;
        app.wait_for("id:chat-options-home")?;
        app.press("id:chat-options-agent")?;
        for id in peno_provider_icons::PROVIDER_IDS {
            app.wait_for(&format!("id:chat-draft-agent-{id} >> id:chat-agent-svg"))?;
        }
        app.wait_for("id:chat-draft-agent-future")?;
        assert_eq!(
            app.screen()
                .count("id:chat-draft-agent-future >> id:chat-agent-svg")?,
            0,
            "an unknown provider ID uses the local fallback, never a wrong logo"
        );
        assert!(
            app.screen()
                .matches("id:chat-draft-agent-future >> text:F")?
        );
    }
    Ok(())
}

#[test]
fn all_bundled_provider_svgs_parse_for_nsh_vector_rendering() {
    for id in peno_provider_icons::PROVIDER_IDS {
        let markup = peno_provider_icons::svg(id).unwrap();
        assert!(nsh_core::svg::size(markup.as_bytes()).is_ok(), "{id} size");
        let drawing = nsh_core::svg::drawing(markup).unwrap();
        assert!(!drawing.ops.is_empty(), "{id} has no drawable operations");
    }
}

#[component]
fn WorkspaceSettingsFlow() -> impl IntoElement {
    let routes = signal(vec![Route::Home]);
    let chat = Chat::new(routes);
    let (tx, mut rx) = mpsc::channel(1);
    chat.commands.replace(Some(tx));
    chat.phase.set(Phase::Online);
    let capabilities = Capabilities {
        manage: true,
        ..Default::default()
    };
    let initial = vec![
        Workspace {
            id: 1,
            name: "Demo".into(),
            icon: None,
            sessions: vec![],
            truncated: false,
        },
        Workspace {
            id: 2,
            name: "Studio".into(),
            icon: Some(probe::app::WorkspaceIcon::Builtin { id: "star".into() }),
            sessions: vec![],
            truncated: false,
        },
    ];
    chat.active_workspace.set(1);
    chat.apply(
        View::Workspaces {
            active: 1,
            workspaces: initial.clone(),
            agent: None,
            agents: vec![],
            capabilities,
            more: false,
        },
        false,
    );
    let log = signal(Vec::<String>::new());
    spawn(async move {
        let mut active = 1;
        let mut workspaces = initial;
        while let Some(command) = rx.recv().await {
            let reply = match command {
                Command::RenameWorkspace { workspace, name } => {
                    log.update(|l| {
                        l.push(format!(
                            "rename:{workspace}:{}",
                            name.clone().unwrap_or_default()
                        ))
                    });
                    if let Some(row) = workspaces.iter_mut().find(|w| w.id == workspace) {
                        row.name = name
                            .map(|name| name.trim().to_owned())
                            .filter(|name| !name.is_empty())
                            .unwrap_or_else(|| {
                                if workspace == 1 { "Demo" } else { "Studio" }.into()
                            });
                    }
                    View::Workspaces {
                        active,
                        workspaces: workspaces.clone(),
                        agent: None,
                        agents: vec![],
                        capabilities,
                        more: false,
                    }
                }
                Command::SetWorkspaceIcon { workspace, icon } => {
                    log.update(|l| {
                        l.push(format!(
                            "icon:{workspace}:{}",
                            icon.clone().unwrap_or_default()
                        ))
                    });
                    if let Some(row) = workspaces.iter_mut().find(|w| w.id == workspace) {
                        row.icon = icon.map(|id| probe::app::WorkspaceIcon::Builtin { id });
                    }
                    View::Workspaces {
                        active,
                        workspaces: workspaces.clone(),
                        agent: None,
                        agents: vec![],
                        capabilities,
                        more: false,
                    }
                }
                Command::SetWorkspaceIconImage {
                    workspace,
                    attachment,
                } => {
                    log.update(|l| l.push(format!("upload:{workspace}:{}", attachment.name)));
                    if let Some(row) = workspaces.iter_mut().find(|w| w.id == workspace) {
                        row.icon = Some(probe::app::WorkspaceIcon::Image {
                            hash: attachment.sha256,
                        });
                    }
                    View::Workspaces {
                        active,
                        workspaces: workspaces.clone(),
                        agent: None,
                        agents: vec![],
                        capabilities,
                        more: false,
                    }
                }
                Command::RefreshWorkspaceIcon { workspace } => {
                    log.update(|l| l.push(format!("git:{workspace}")));
                    View::Workspaces {
                        active,
                        workspaces: workspaces.clone(),
                        agent: None,
                        agents: vec![],
                        capabilities,
                        more: false,
                    }
                }
                Command::LoadWorkspaceIcon { workspace, hash } => {
                    log.update(|l| l.push(format!("load:{workspace}:{hash}")));
                    View::WorkspaceIcon {
                        workspace,
                        hash,
                        mime: "image/png".into(),
                        data: String::new(),
                    }
                }
                Command::RemoveWorkspace { workspace } => {
                    log.update(|l| l.push(format!("remove:{workspace}")));
                    workspaces.retain(|w| w.id != workspace);
                    if active == workspace {
                        active = workspaces.first().map(|w| w.id).unwrap_or(0);
                    }
                    View::Workspaces {
                        active,
                        workspaces: workspaces.clone(),
                        agent: None,
                        agents: vec![],
                        capabilities,
                        more: false,
                    }
                }
                other => panic!("unexpected command: {other:?}"),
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
        .child(text(move || format!("log:{}", log.with(|l| l.join("|")))))
}

#[test]
fn workspace_settings_rename_icon_clear_and_remove() -> Result<(), String> {
    use nsh_testing::DialogAnswer;

    let mut app = Headless::start(EngineConfig::new(nsh_testing::windowed_root::<
        WorkspaceSettingsFlow,
    >()))
    .unwrap();
    app.answer_dialogs_myself();
    app.wait_for("id:workspace-1 >> text:Demo")?;
    app.wait_for("id:workspace-2 >> text:Studio")?;

    // Rename workspace 1 from the workspace actions sheet and keep the sheet state in sync.
    app.long_press("id:workspace-1")?;
    app.wait_for("id:workspace-settings-1")?;
    app.press("id:workspace-settings-1")?;
    app.wait_for("id:workspace-settings-sheet")?;
    app.clear("id:workspace-settings-name")?;
    app.type_text("id:workspace-settings-name", "Renamed")?;
    app.press("id:workspace-settings-done")?;
    app.wait_for("text:log:rename:1:Renamed")?;
    app.wait_for("id:workspace-1 >> text:Renamed")?;
    app.wait_for_gone("id:workspace-settings-sheet", Duration::from_secs(2))?;
    app.wait_for("text:No sessions yet")?;

    // Built-in icon and clear restore the default folder icon.
    app.long_press("id:workspace-1")?;
    app.wait_for("id:workspace-settings-1")?;
    app.press("id:workspace-settings-1")?;
    app.wait_for("id:workspace-settings-sheet")?;
    app.press("id:workspace-icon-rocket")?;
    app.wait_for("text:log:rename:1:Renamed|icon:1:rocket")?;
    for _ in 0..100 {
        if app.screen().enabled("id:workspace-icon-clear")? {
            break;
        }
        app.wait(Duration::from_millis(10))?;
    }
    app.press("id:workspace-icon-clear")?;
    app.wait_for("text:log:rename:1:Renamed|icon:1:rocket|icon:1:")?;
    for _ in 0..100 {
        if app.screen().enabled("id:workspace-settings-done")? {
            break;
        }
        app.wait(Duration::from_millis(10))?;
    }
    app.press("id:workspace-settings-done")?;
    app.wait_for_gone("id:workspace-settings-sheet", Duration::from_secs(2))?;

    // Blank name resets to the folder name.
    app.long_press("id:workspace-2")?;
    app.wait_for("id:workspace-settings-2")?;
    app.press("id:workspace-settings-2")?;
    app.wait_for("id:workspace-settings-sheet")?;
    app.clear("id:workspace-settings-name")?;
    app.type_text("id:workspace-settings-name", "  ")?;
    app.press("id:workspace-settings-done")?;
    app.wait_for("text:log:rename:1:Renamed|icon:1:rocket|icon:1:|rename:2:")?;
    app.wait_for("id:workspace-2 >> text:Studio")?;

    // Remote repository icon action goes through the daemon.
    app.long_press("id:workspace-2")?;
    app.wait_for("id:workspace-settings-2")?;
    app.press("id:workspace-settings-2")?;
    app.wait_for("id:workspace-settings-sheet")?;
    app.press("id:workspace-icon-git")?;
    app.wait_for("text:log:rename:1:Renamed|icon:1:rocket|icon:1:|rename:2:|git:2")?;

    // Deleting requires confirmation and removes only the workspace row.
    app.press("id:workspace-delete")?;
    for _ in 0..50 {
        if app.pending_dialog().is_some() {
            break;
        }
        app.wait(Duration::from_millis(20))?;
    }
    assert!(app.pending_dialog().is_some());
    app.answer_dialog(DialogAnswer::Press("Delete".into()))?;
    app.wait_for("text:log:rename:1:Renamed|icon:1:rocket|icon:1:|rename:2:|git:2|remove:2")?;
    app.wait_for_gone("id:workspace-2", Duration::from_secs(2))?;
    app.wait_for("id:workspace-1")?;
    Ok(())
}

fn test_workspace_png() -> (Vec<u8>, String) {
    use sha2::{Digest, Sha256};
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        3,
        2,
        image::Rgba([220, 80, 20, 255]),
    ))
    .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
    .unwrap();
    let hash = Sha256::digest(&png)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    (png, hash)
}

#[component]
fn WorkspaceIconFlow() -> impl IntoElement {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let (png, hash) = test_workspace_png();
    let data = STANDARD.encode(&png);
    let routes = signal(vec![Route::Home]);
    let chat = Chat::new(routes);
    let (tx, mut rx) = mpsc::channel(4);
    chat.commands.replace(Some(tx));
    chat.phase.set(Phase::Online);
    let capabilities = Capabilities {
        manage: true,
        ..Default::default()
    };
    chat.active_workspace.set(1);
    chat.apply(
        View::Workspaces {
            active: 1,
            workspaces: vec![Workspace {
                id: 1,
                name: "Image workspace".into(),
                icon: Some(probe::app::WorkspaceIcon::Image { hash: hash.clone() }),
                sessions: vec![],
                truncated: false,
            }],
            agent: None,
            agents: vec![],
            capabilities,
            more: false,
        },
        false,
    );
    chat.flush_navigation();
    spawn(async move {
        while let Some(command) = rx.recv().await {
            let reply = match command {
                Command::LoadWorkspaceIcon {
                    workspace,
                    hash: requested,
                } => {
                    assert_eq!(requested, hash);
                    View::WorkspaceIcon {
                        workspace,
                        hash: hash.clone(),
                        mime: "image/png".into(),
                        data: data.clone(),
                    }
                }
                other => panic!("unexpected command: {other:?}"),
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
        .child(text(move || {
            format!(
                "cache:{}",
                chat.workspace_icon_cache.with(|cache| cache
                    .keys()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(","))
            )
        }))
}

#[test]
fn image_workspace_icon_is_fetched_and_cached() -> Result<(), String> {
    let (_, hash) = test_workspace_png();
    let mut app = Headless::start(EngineConfig::new(nsh_testing::windowed_root::<
        WorkspaceIconFlow,
    >()))
    .unwrap();
    app.wait_for(&format!("text:cache:{hash}"))?;
    assert!(
        app.screen()
            .matches("id:workspace-1 >> text:Image workspace")?
    );
    Ok(())
}

struct IconPhotos;

impl nsh_core::picker::PickerBackend for IconPhotos {
    fn pick_images(&self, request: nsh_core::picker::PickRequest) -> nsh_core::picker::PickFuture {
        assert_eq!(request.limit, 1);
        assert_eq!(request.max_dimension.unwrap().0, 512);
        Box::pin(async {
            let (png, _) = test_workspace_png();
            vec![nsh_core::picker::PickedFile::new(
                "icon.png",
                "image/png",
                nsh_core::ImageData::new(png),
            )]
        })
    }
}

#[test]
fn workspace_icon_upload_uses_picker_and_sends_attachment_command() -> Result<(), String> {
    let (_, hash) = test_workspace_png();
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<WorkspaceSettingsFlow>());
    config.picker = Some(Arc::new(IconPhotos));
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:workspace-2 >> text:Studio")?;
    app.long_press("id:workspace-2")?;
    app.wait_for("id:workspace-settings-2")?;
    app.press("id:workspace-settings-2")?;
    app.wait_for("id:workspace-settings-sheet")?;
    app.press("id:workspace-icon-upload")?;
    app.wait_for_gone("id:workspace-settings-sheet", Duration::from_secs(2))?;
    app.wait_for(&format!("text:log:upload:2:icon.png|load:2:{hash}"))?;
    Ok(())
}
