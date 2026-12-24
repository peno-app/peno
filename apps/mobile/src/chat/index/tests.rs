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
            status: Status::Idle,
            writable: false,
            pinned: true,
            updated_at_ms: None,
        }],
        truncated: false,
        capabilities: Capabilities::default(),
    }
}

#[component]
fn Fixture() -> impl IntoElement {
    let routes = signal(vec![Route::Home]);
    let chat = Chat::new(signal(String::new()), routes);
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
fn session_agent_uses_the_desktop_icon_without_a_local_provider() -> Result<(), String> {
    for scheme in [ColorScheme::Light, ColorScheme::Dark] {
        let mut app = start(scheme, 1.);
        let icon = "id:chat-open-7 >> id:chat-agent-icon";
        let name = "id:chat-open-7 >> text:Future Agent";
        app.wait_for(icon)?;
        let bounds = app.screen().layout(icon)?.unwrap().bounds;
        let label = app.screen().layout(name)?.unwrap().bounds;
        assert_eq!(label.origin.x - bounds.right(), px(4.));
        assert_eq!(bounds.size, Size::new(px(24.), px(24.)));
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
        let row = app.screen().accessibility(Some("id:chat-open-7"))?.unwrap();
        assert_eq!(row.name.matches("Future Agent").count(), 1);
        assert!(row.name.contains("Read-only"));
        app.press("id:chat-search-open")?;
        app.type_text("id:chat-search", "future")?;
        app.wait_for(icon)?;
        app.press("Replace")?;
        app.wait_for_gone(icon, Duration::from_secs(2))?;
        app.wait_for(name)?;
        assert_eq!(app.screen().input_text("id:chat-search")?, Some("future"));
        assert_eq!(
            app.screen().layout(name)?.unwrap().bounds.origin.x,
            bounds.origin.x
        );
    }
    Ok(())
}

#[test]
fn folder_switcher_separates_the_current_sessions_from_open_folders() -> Result<(), String> {
    let mut app = start(ColorScheme::Light, 1.);
    app.wait_for("role:button[Demo, 1 session, Connected, 2 folders]")?;
    let bounds = |selector| app.screen().layout(selector).unwrap().unwrap().bounds;
    let name = bounds("id:chat-devices >> text:Demo");
    let sessions = bounds("id:chat-devices >> text:1 session");
    let folders = bounds("id:chat-devices >> text:2 folders");
    assert_eq!(sessions.origin.x, name.origin.x);
    assert!(sessions.origin.y >= name.bottom());
    assert!(folders.origin.x > sessions.right());
    assert!(folders.origin.x >= name.right());
    app.press("Many")?;
    app.wait_for("id:chat-devices >> text:96 sessions")?;
    app.wait_for("id:chat-devices >> text:2 folders")?;
    app.press("Empty")?;
    app.wait_for("id:chat-devices >> text:0 sessions")?;
    app.wait_for("No sessions yet")
}

#[test]
fn partial_session_counts_follow_the_folder_and_survive_search() -> Result<(), String> {
    let mut app = start(ColorScheme::Dark, 1.5);
    app.press("Switch")?;
    app.wait_for("id:chat-devices >> text:Showing 1 session")?;
    let folders = app
        .screen()
        .layout("id:chat-devices >> text:1 folder")?
        .unwrap();
    let sessions = app
        .screen()
        .layout("id:chat-devices >> text:Showing 1 session")?
        .unwrap();
    assert!(!folders.clipped && !sessions.clipped);
    let button = app.screen().layout("id:chat-devices")?.unwrap().bounds;
    assert!(folders.bounds.origin.y >= sessions.bounds.bottom());
    assert!(folders.bounds.bottom() <= button.bottom());
    app.press("id:chat-search-open")?;
    app.wait_for("Recent sessions only")?;
    app.press("id:chat-search-cancel")?;
    app.wait_for("id:chat-devices >> text:Showing 1 session")?;
    app.press("Replace")?;
    app.wait_for("role:button[Demo, 1 session, Connected, 2 folders]")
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
    app.wait_for("id:chat-devices >> text:2 folders")?;
    app.press("role:button[Search sessions]")?;
    assert!(!app.shows("id:chat-devices"));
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
    app.wait_for("id:chat-devices")?;
    app.press("id:chat-search-open")?;
    assert_eq!(app.screen().input_text("id:chat-search")?, Some(""));
    app.press_key("escape")?;
    app.wait_for("id:chat-search-open")?;
    app.press("id:chat-devices")?;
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
    app.wait_for("role:button[Demo，1 个会话，已连接，2 个文件夹]")?;
    app.wait_for("id:chat-devices >> text:1 个会话")?;
    app.wait_for("id:chat-devices >> text:2 个文件夹")?;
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
    app.wait_for("role:button[Review, Future Agent, 只读, 已置顶]")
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
    app.press("id:chat-search-open")?;
    app.type_text("id:chat-search", "93")?;
    app.wait_for("id:chat-open-93 >> text:Session 93")?;
    let title = app.screen().layout("text:Session 93")?.unwrap();
    assert!(!title.clipped && title.bounds.size.height > px(0.));
    app.press("id:chat-open-93")?;
    app.wait_for("Opened 93")
}
