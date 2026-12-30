use super::*;

fn credentials(token: &str, peer_id: &str) -> Credentials {
    Credentials {
        url: "wss://relay.example/v2/ws".into(),
        device_id: "phone-1".into(),
        token: token.into(),
        private_key: "private".into(),
        public_key: "public".into(),
        pairing_id: "pair-1".into(),
        peer_id: peer_id.into(),
        peer_key: "peer-key".into(),
        secret: "secret".into(),
        direct: Vec::new(),
        last_direct: None,
    }
}

#[component]
fn FolderPicker() -> impl IntoElement {
    let routes = signal(vec![Route::Home]);
    let chat = Chat::new(routes);
    chat.devices
        .update(|d| d.add(credentials("token", "desktop")));
    let directory = move |names: Vec<String>| {
        chat.apply(
            View::Workspaces {
                active: 1,
                workspaces: names
                    .into_iter()
                    .enumerate()
                    .map(|(index, name)| probe::app::Workspace {
                        id: index as u64 + 1,
                        name,
                        icon: None,
                        sessions: vec![],
                        truncated: false,
                    })
                    .collect(),
                agent: None,
                agents: vec![],
                capabilities: Capabilities::default(),
                more: false,
            },
            false,
        );
    };
    directory(vec!["Test".into(), "kiroTest".into()]);
    view()
        .flex_1()
        .child(
            nav_stack()
                .flex_1()
                .w_full()
                .child(chat.home_page(routes))
                .child(when(
                    move || routes.with(|r| r.contains(&Route::Devices)),
                    move || chat.devices_page(),
                )),
        )
        .child(button().child(text("Many")).on_press(move || {
            directory((1..=90).map(|id| format!("Folder {id}")).collect());
        }))
        .child(
            button()
                .child(text("Clear"))
                .on_press(move || directory(vec![])),
        )
}

#[test]
fn folders_share_label_alignment_and_only_mark_the_confirmed_choice() -> Result<(), String> {
    let mut app =
        nsh_testing::Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            FolderPicker,
        >()))
        .unwrap();
    app.wait_for("role:button[Test, 0 sessions]")?;
    let bounds = |s| app.screen().layout(s).unwrap().unwrap().bounds;
    let first = bounds("id:workspace-1 >> text:Test");
    let second = bounds("id:workspace-2 >> text:kiroTest");
    assert_eq!(first.origin.x, second.origin.x);
    assert!(bounds("id:workspace-2").size.height >= px(48.));
    let desktops = bounds("id:chat-online-status");
    let search = bounds("id:chat-search-open");
    assert!(search.bottom() <= desktops.origin.y);
    assert!(desktops.size.height >= px(82.));
    assert!(desktops.bottom() <= first.origin.y);
    assert!(app.screen().selected("id:workspace-1")?);
    assert!(!app.screen().selected("id:workspace-2")?);
    assert!(bounds("No sessions yet").bottom() < second.origin.y);
    app.press("role:button[kiroTest, 0 sessions]")?;
    app.wait_for("id:workspace-empty-2")?;
    assert!(app.screen().enabled("id:workspace-1")?);
    assert!(app.screen().selected("id:workspace-1")?);
    app.press("id:workspace-1")?;
    app.wait_for_gone("text:No sessions yet", Duration::from_secs(2))?;
    app.wait_for("id:workspace-empty-2")?;
    assert!(!app.shows("Loading sessions…"));
    app.press("Clear")?;
    app.wait_for("Open a folder in the desktop app to see it here.")?;
    app.press("id:chat-devices")?;
    app.wait_for("id:desktop-add")
}

#[test]
fn folders_follow_visual_order_for_keyboard_activation() -> Result<(), String> {
    let mut config = nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<FolderPicker>());
    // The headless driver tabs through buttons in the desktop idiom.
    config.environment.os = nsh_core::platform::Os::MacOs;
    config.environment.idiom = nsh_core::platform::Idiom::Desktop;
    config.environment.reduce_motion = true;
    let mut app = nsh_testing::Headless::start(config).unwrap();
    app.wait_for("role:button[kiroTest, 0 sessions]")?;
    let background = |app: &nsh_testing::Headless| {
        app.screen()
            .view_style("id:workspace-2")
            .unwrap()
            .unwrap()
            .background_color
    };
    let rest = background(&app);
    app.hover("id:workspace-2")?;
    assert_ne!(background(&app), rest);
    // The in-page search control is now in the same keyboard order as the
    // desktop switcher and workspace disclosures. New session is disabled.
    for _ in 0..5 {
        app.press_key("tab")?;
    }
    app.press_key("enter")?;
    app.wait_for("id:workspace-empty-2")
}

#[test]
fn folders_recycle_by_id_at_large_type() -> Result<(), String> {
    let mut config = nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<FolderPicker>());
    config.environment.color_scheme = nsh_engine::ColorScheme::Dark;
    config.environment.locale = nsh_core::platform::Locale::parse("zh-CN").unwrap();
    config.environment.locale_settings.languages =
        nsh_core::platform::Languages::one(config.environment.locale);
    config.environment.reduce_motion = true;
    config.environment.font_scale = 1.6;
    config.clock = nsh_engine::Clock::manual(std::time::SystemTime::UNIX_EPOCH);
    config.viewport = Size::new(px(320.), px(640.));
    let mut app = nsh_testing::Headless::start(config).unwrap();
    app.wait_for("role:button[Test，0 个会话]")?;
    assert!(
        !app.screen()
            .layout("role:button[我的电脑]")?
            .unwrap()
            .clipped
    );
    app.press("Many")?;
    app.scroll("id:chat-sessions", px(10000.))?;
    app.wait_for("id:workspace-90 >> text:Folder 90")?;
    app.press("role:button[Folder 90，0 个会话]")?;
    app.scroll("id:chat-sessions", px(500.))?;
    app.wait_for("id:workspace-empty-90")
}

#[test]
fn legacy_saved_devices_with_workspace_still_deserialize() {
    let legacy = serde_json::json!({
        "entries": [{
            "id": 7,
            "workspace": "Studio",
            "credentials": credentials("token", "peer-7"),
        }],
        "active": 7,
        "serial": 7,
    });
    let devices: Devices = serde_json::from_value(legacy).unwrap();
    assert_eq!(devices.entries[0].alias, "");
    assert_eq!(devices.entries[0].host_name, "");
    assert_eq!(devices.entries[0].credentials.peer_id, "peer-7");
}

#[test]
fn host_name_is_the_default_desktop_label_until_aliased() -> Result<(), String> {
    #[component]
    fn HostNameHarness() -> impl IntoElement {
        let mut devices = Devices::default();
        devices.add(credentials("token-1", "desktop-1"));
        let fallback = devices.entries[0].label();
        let first = devices.set_active_host_name("  Studio Mac  ");
        let duplicate = devices.set_active_host_name("Studio Mac");
        let host_label = devices.entries[0].label();
        devices.entries[0].alias = "Office Mac".into();
        let alias_label = devices.entries[0].label();
        devices.entries[0].alias.clear();
        let restored_label = devices.entries[0].label();
        view()
            .child(text(fallback).test_id("fallback"))
            .child(text(host_label).test_id("host"))
            .child(text(alias_label).test_id("alias"))
            .child(text(restored_label).test_id("restored"))
            .child(text(format!("{first}|{duplicate}")).test_id("changed"))
    }

    let mut app =
        nsh_testing::Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            HostNameHarness,
        >()))
        .map_err(|e| e.to_string())?;
    app.wait_for("text:Desktop 1")?;
    app.wait_for("text:Studio Mac")?;
    app.wait_for("text:Office Mac")?;
    app.wait_for("text:true|false")?;
    Ok(())
}

#[test]
fn desktop_alias_can_be_set_cleared_and_shown_on_home_title() -> Result<(), String> {
    use nsh_testing::DialogAnswer;

    #[component]
    fn AliasHarness() -> impl IntoElement {
        let routes = signal(vec![Route::Home]);
        let chat = Chat::new(routes);
        chat.devices.update(|d| {
            d.add(credentials("t1", "peer-1"));
            d.add(credentials("t2", "peer-2"));
        });
        chat.phase.set(Phase::Online);
        view()
            .flex_1()
            .child(
                nav_stack()
                    .flex_1()
                    .w_full()
                    .child(chat.home_page(routes))
                    .child(when(
                        move || routes.with(|r| r.contains(&Route::Devices)),
                        move || chat.devices_page(),
                    )),
            )
            .child(
                button()
                    .test_id("back-home-test")
                    .child(text("Back home"))
                    .on_press(move || chat.routes.set(vec![Route::Home])),
            )
    }

    let wait_dialog = |app: &mut nsh_testing::Headless| {
        for _ in 0..50 {
            if app.pending_dialog().is_some() {
                return Ok(());
            }
            app.wait(Duration::from_millis(20))?;
        }
        Err("desktop alias dialog did not appear".to_owned())
    };

    let mut app =
        nsh_testing::Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            AliasHarness,
        >()))
        .map_err(|e| e.to_string())?;
    app.answer_dialogs_myself();
    app.wait_for("text:Desktop 2")?;

    app.press("id:chat-devices")?;
    app.wait_for("id:desktop-add")?;
    app.press("id:desktop-alias-2")?;
    wait_dialog(&mut app)?;
    app.answer_dialog(DialogAnswer::TypeAndPress {
        text: "  办公室 Mac  ".into(),
        button: "Save".into(),
    })?;
    app.wait_for("办公室 Mac")?;
    app.press("id:back-home-test")?;

    // The desktop switcher now carries the alias below the Sessions heading.
    app.wait_for("text:办公室 Mac")?;
    assert!(!app.screen().matches("text:Desktop 2")?);
    app.press("id:chat-online-status")?;
    app.wait_for("id:desktop-add")?;

    // Clearing the alias restores the default desktop name on the Home title.
    app.press("id:desktop-alias-2")?;
    wait_dialog(&mut app)?;
    app.answer_dialog(DialogAnswer::TypeAndPress {
        text: "   ".into(),
        button: "Save".into(),
    })?;
    app.press("id:back-home-test")?;
    app.wait_for("text:Desktop 2")?;
    assert!(!app.shows("办公室 Mac"));
    Ok(())
}

#[test]
fn device_name_can_be_set_and_cleared() -> Result<(), String> {
    use nsh_testing::DialogAnswer;

    #[component]
    fn DeviceNameHarness() -> impl IntoElement {
        let routes = signal(vec![Route::Devices]);
        let chat = Chat::new(routes);
        view()
            .flex_1()
            .child(nav_stack().flex_1().w_full().child(chat.devices_page()))
    }

    let wait_dialog = |app: &mut nsh_testing::Headless| {
        for _ in 0..50 {
            if app.pending_dialog().is_some() {
                return Ok(());
            }
            app.wait(Duration::from_millis(20))?;
        }
        Err("device name dialog did not appear".to_owned())
    };

    let storage = nsh_testing::MemoryStorage::new(std::iter::empty::<(String, String)>());
    let mut config =
        nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<DeviceNameHarness>());
    config.storage = Some(storage.clone());
    let mut app = nsh_testing::Headless::start(config).map_err(|e| e.to_string())?;
    app.answer_dialogs_myself();
    app.wait_for("id:device-name-row")?;
    let default_name = crate::device_name::system_identity().name.clone();
    app.wait_for(&format!("text:{default_name}"))?;

    app.press("id:device-name-row")?;
    wait_dialog(&mut app)?;
    app.answer_dialog(DialogAnswer::TypeAndPress {
        text: "  工作室手机  ".into(),
        button: "Save".into(),
    })?;
    app.wait_for("text:工作室手机")?;
    assert_eq!(
        storage.entries().get("device_name_v1").map(String::as_str),
        Some("工作室手机")
    );
    assert!(!app.shows(&format!("text:{default_name}")));

    app.press("id:device-name-row")?;
    wait_dialog(&mut app)?;
    app.answer_dialog(DialogAnswer::TypeAndPress {
        text: "   ".into(),
        button: "Save".into(),
    })?;
    app.wait_for_gone("text:工作室手机", Duration::from_secs(2))?;
    app.wait_for(&format!("text:{default_name}"))?;
    assert!(!storage.entries().contains_key("device_name_v1"));
    Ok(())
}

#[test]
fn devices_page_fits_large_type_in_dark_chinese_without_clipping() -> Result<(), String> {
    #[component]
    fn BigTypeDevices() -> impl IntoElement {
        let routes = signal(vec![Route::Devices]);
        let chat = Chat::new(routes);
        chat.devices.update(|d| {
            d.add(credentials("t1", "peer-1"));
            d.add(credentials("t2", "peer-2"));
            d.entries[0].alias = "放在客厅角落里连接显示器的主力工作站电脑".into();
        });
        view()
            .flex_1()
            .child(nav_stack().flex_1().w_full().child(chat.devices_page()))
    }

    let mut config = nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<BigTypeDevices>());
    config.environment.color_scheme = nsh_engine::ColorScheme::Dark;
    config.environment.locale = nsh_core::platform::Locale::parse("zh-CN").unwrap();
    config.environment.locale_settings.languages =
        nsh_core::platform::Languages::one(config.environment.locale);
    config.environment.reduce_motion = true;
    config.environment.font_scale = 1.6;
    config.clock = nsh_engine::Clock::manual(std::time::SystemTime::UNIX_EPOCH);
    config.viewport = Size::new(px(320.), px(640.));
    let mut app = nsh_testing::Headless::start(config).map_err(|e| e.to_string())?;
    app.wait_for("id:desktop-add")?;
    app.wait_for("id:chat-disconnect")?;
    assert!(!app.screen().layout("id:chat-disconnect")?.unwrap().clipped);
    for _ in 0..8 {
        if app
            .screen()
            .layout("id:desktop-alias-2")?
            .is_some_and(|l| !l.clipped)
        {
            break;
        }
        app.scroll("id:devices-scroll", px(-300.))?;
    }
    let alias = app.screen().layout("id:desktop-alias-2")?.unwrap();
    assert!(!alias.clipped);
    let select = app.screen().layout("id:desktop-2")?.unwrap();
    assert!(select.bounds.right() <= alias.bounds.origin.x + px(1.));
    Ok(())
}

#[test]
fn resumed_pairing_keeps_its_preview_cache_identity() {
    let mut devices = Devices::default();
    devices.add(credentials("old-token", "desktop-1"));
    let old_key = devices.draft_key();
    devices.add(credentials("rotated-token", "desktop-1"));
    assert_eq!(devices.entries.len(), 1);
    assert_eq!(devices.draft_key(), old_key);
    assert_eq!(devices.current().unwrap().token, "rotated-token");

    devices.add(credentials("other-peer-token", "desktop-2"));
    assert_eq!(devices.entries.len(), 2);
    assert_ne!(devices.draft_key(), old_key);
}
#[test]
fn direct_only_credentials_use_direct_endpoint_and_skip_relay_tokens() {
    let mut devices = Devices::default();
    let first = "ws://192.168.1.20:6769/v2/link";
    let second = "ws://192.168.1.21:6769/v2/link";
    let mut direct = Credentials {
        url: String::new(),
        device_id: "phone-1".into(),
        token: String::new(),
        private_key: "private".into(),
        public_key: "public".into(),
        pairing_id: "pair-1".into(),
        peer_id: "host-1".into(),
        peer_key: "peer-key".into(),
        secret: "secret".into(),
        direct: vec![first.into(), second.into()],
        last_direct: Some(first.into()),
    };
    devices.add(direct.clone());
    assert!(devices.relay_token("").is_none());
    let saved = devices.current().unwrap();
    assert_eq!(saved.last_direct.as_deref(), Some(first));

    direct.last_direct = Some(second.into());
    devices.replace_credentials(&direct);
    let saved = devices.current().unwrap();
    assert_eq!(saved.last_direct.as_deref(), Some(second));
    assert_eq!(devices.entries.len(), 1);
}

#[test]
fn connected_desktop_shows_latency_and_hides_it_when_unpaired_or_offline() -> Result<(), String> {
    #[component]
    fn LatencyHarness() -> impl IntoElement {
        let routes = signal(vec![Route::Devices]);
        let chat = Chat::new(routes);
        chat.devices.update(|d| {
            d.add(credentials("t1", "peer-1"));
            d.add(credentials("t2", "peer-2"));
        });
        chat.phase.set(Phase::Online);
        chat.transport.set(Some(probe::link::Transport::Direct));
        chat.latency.set(Some(12));
        view()
            .flex_1()
            .child(nav_stack().flex_1().w_full().child(chat.devices_page()))
    }

    let mut app =
        nsh_testing::Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            LatencyHarness,
        >()))
        .map_err(|e| e.to_string())?;
    app.wait_for("id:desktop-latency-2")?;
    app.wait_for("text:12 ms")?;
    assert!(!app.shows("id:desktop-latency-1"));
    Ok(())
}
