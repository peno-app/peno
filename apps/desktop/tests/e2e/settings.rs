//! Settings, appearance, language and mobile diagnostics end-to-end tests.

use super::support::*;
use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_testing::DialogAnswer;

#[test]
fn about_settings_show_logo_and_updates_card_in_development_builds() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("updates-dev");
    app.wait_for("Open Folder").unwrap();
    app.press("id:settings-open").unwrap();
    app.wait_for("id:settings-nav-general").unwrap();
    let texts = app.screen().texts();
    assert!(
        texts.iter().all(|text| !text.contains("Check for Updates")
            && !text.contains("检查更新")
            && !text.contains("Update checks are available")),
        "software updates belong on the About tab: {texts:?}"
    );
    app.press("id:settings-nav-about").unwrap();
    app.wait_for("id:about-logo").unwrap();
    app.wait_for("id:about-version").unwrap();
    app.wait_for("Peno").unwrap();
    app.wait_for("Check for Updates").unwrap();
    app.wait_for("Update checks are available in packaged builds.")
        .unwrap();
    let texts = app.screen().texts();
    assert!(
        texts
            .iter()
            .any(|text| text.starts_with("Version ") || text.starts_with("版本 ")),
        "About should show the app version: {texts:?}"
    );
    assert!(
        !app.screen().enabled("id:update-action").unwrap(),
        "development builds cannot check for packaged updates"
    );
}

#[test]
fn mobile_test_has_no_self_test_and_reports_an_invalid_address() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _, _) = start_app("mobile-test");
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.press("id:remote-open").unwrap();
    app.wait_for("id:route-official").unwrap();
    app.wait_for("id:mobile-device-name").unwrap();
    assert!(
        !app.screen()
            .texts()
            .iter()
            .any(|text| text.contains("wss://relay.peno.app")),
        "official relay URL should not be shown"
    );
    assert!(!app.screen().matches("id:desktop-probe-start").unwrap());
    assert!(!app.screen().matches("id:desktop-diagnostics").unwrap());
    app.press("id:route-add").unwrap();
    app.wait_for("id:route-dialog").unwrap();
    app.type_text("id:route-name-input", "Local route").unwrap();
    app.type_text("id:route-address-input", "http://localhost")
        .unwrap();
    app.press("id:route-save").unwrap();
    app.wait_for("Enter a valid wss://host/v2/ws relay address.")
        .unwrap();
    app.press("id:route-cancel").unwrap();
    app.wait_for_gone("id:route-dialog", std::time::Duration::from_secs(2))
        .unwrap();
}

#[test]
fn mobile_settings_edit_device_name_and_manage_routes() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _, _) = start_app("mobile-routes");
    app.wait_for("Open Folder").unwrap();
    app.press("id:remote-open").unwrap();
    app.wait_for("id:mobile-device-name").unwrap();
    app.wait_for("id:route-official").unwrap();
    app.press("id:mobile-device-name-edit").unwrap();
    app.wait_for("id:mobile-device-name-input").unwrap();
    app.clear("id:mobile-device-name-input").unwrap();
    app.type_text("id:mobile-device-name-input", "My Desk")
        .unwrap();
    app.press("id:mobile-device-name-save").unwrap();
    app.wait_for("My Desk").unwrap();
    app.press("id:route-add").unwrap();
    app.wait_for("id:route-dialog").unwrap();
    app.type_text("id:route-name-input", "Home relay").unwrap();
    app.type_text("id:route-address-input", "wss://relay.example.com")
        .unwrap();
    app.press("id:route-save").unwrap();
    app.wait_for_gone("id:route-dialog", std::time::Duration::from_secs(2))
        .unwrap();
    app.wait_for("id:route-item-1").unwrap();
    app.wait_for("Home relay").unwrap();
    app.wait_for("text:wss://relay.example.com/v2/ws").unwrap();
    app.press("id:route-edit-1").unwrap();
    app.wait_for("id:route-dialog").unwrap();
    app.clear("id:route-name-input").unwrap();
    app.type_text("id:route-name-input", "Home relay 2")
        .unwrap();
    app.clear("id:route-address-input").unwrap();
    app.type_text("id:route-address-input", "wss://relay2.example.com")
        .unwrap();
    app.press("id:route-save").unwrap();
    app.wait_for_gone("id:route-dialog", std::time::Duration::from_secs(2))
        .unwrap();
    app.wait_for("id:route-item-1").unwrap();
    app.wait_for("Home relay 2").unwrap();
    app.wait_for("text:wss://relay2.example.com/v2/ws").unwrap();
    app.press("id:route-delete-1").unwrap();
    app.wait_for_gone("id:route-item-1", std::time::Duration::from_secs(2))
        .unwrap();
    app.wait_for("id:route-official").unwrap();
    app.press("id:mobile-device-name-edit").unwrap();
    app.wait_for("id:mobile-device-name-input").unwrap();
    app.clear("id:mobile-device-name-input").unwrap();
    app.press("id:mobile-device-name-save").unwrap();
    app.wait_for_gone("My Desk", std::time::Duration::from_secs(2))
        .unwrap();
}

fn add_route(desktop: &mut Headless, name: &str, address: &str) {
    desktop.press("id:route-add").unwrap();
    desktop.wait_for("id:route-dialog").unwrap();
    desktop.type_text("id:route-name-input", name).unwrap();
    desktop
        .type_text("id:route-address-input", address)
        .unwrap();
    desktop.press("id:route-save").unwrap();
    desktop
        .wait_for_gone("id:route-dialog", std::time::Duration::from_secs(2))
        .unwrap();
}

fn with_mobile_session(
    tag: &str,
    direct: bool,
    setup: impl FnOnce(&std::path::Path),
    run: impl FnOnce(&mut Headless, &mut Headless),
) {
    use nsh_app_peno_mobile::Shell as Phone;
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let daemon_dir = temp_dir(&format!("agent-daemon-{tag}"));
    let _ = std::fs::remove_dir_all(&daemon_dir);
    // Restore process-wide overrides even if a pairing assertion unwinds. Otherwise
    // subsequent fixture apps can silently attach to this test's daemon directory.
    struct RestoreEnv([(&'static str, Option<std::ffi::OsString>); 6]);
    impl Drop for RestoreEnv {
        fn drop(&mut self) {
            // SAFETY: the test still holds ENV_LOCK when this guard drops.
            for (key, old) in &self.0 {
                unsafe {
                    match old {
                        Some(value) => std::env::set_var(key, value),
                        None => std::env::remove_var(key),
                    }
                }
            }
        }
    }
    let _restore = RestoreEnv(
        [
            "NSH_PENO_DIRECT_PORT",
            "NSH_RELAY_URL",
            "NSH_PENO_DAEMON_DIR",
            "NSH_DAEMON_BIN",
            "NSH_PENO_NO_STATE",
            "NSH_PENO_HOME",
        ]
        .map(|key| (key, std::env::var_os(key))),
    );
    configure_fake_agents();
    // The daemon reads these once at startup, before start_app configures the UI.
    // Use a private, persistent store even if a previous test disabled persistence.
    unsafe {
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::set_var("NSH_PENO_HOME", &daemon_dir);
        std::env::set_var("NSH_PENO_DAEMON_DIR", &daemon_dir);
        std::env::remove_var("NSH_DAEMON_BIN");
        if direct {
            std::env::set_var("NSH_PENO_DIRECT_PORT", "0");
            std::env::set_var("NSH_RELAY_URL", "ws://127.0.0.1:1/v2/ws");
        }
    }
    let daemon =
        peno_daemon::local::spawn_background(daemon_dir.to_path_buf()).expect("start daemon");
    let (mut desktop, project, _) = start_app(tag);
    setup(&project);
    desktop.wait_for("Open Folder").unwrap();
    desktop.press("Open Folder").unwrap();
    desktop.wait_for("New Session").unwrap();
    desktop
        .type_text(input_selector(), "desktop question")
        .unwrap();
    desktop.submit(input_selector()).unwrap();
    desktop.wait_for("Received: desktop question").unwrap();
    desktop.press("id:remote-open").unwrap();
    if direct {
        desktop.press("id:setting-lan-access").unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let state = read_state_pretty(&daemon_dir);
            if state.contains("\"lan_access\": true") {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "daemon did not persist LAN access: {state}"
            );
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    } else {
        add_route(&mut desktop, "Local route", "ws://127.0.0.1:8080/v2/ws");
    }
    desktop.wait_for("Generate pairing code").unwrap();
    desktop.press("id:share-start").unwrap();
    desktop.wait_for("Copy pairing code").unwrap();
    desktop.press("id:share-copy").unwrap();
    desktop.wait_for("Pairing code copied").unwrap();
    let ticket = desktop
        .screen()
        .clipboard()
        .expect("pairing code")
        .to_owned();
    assert!(ticket.starts_with("peno://pair?"));
    use nsh_core::picker::{FilePickRequest, PickFuture, PickRequest, PickedFile, PickerBackend};
    struct Picker;
    impl PickerBackend for Picker {
        fn pick_images(&self, _: PickRequest) -> PickFuture {
            Box::pin(async { vec![] })
        }
        fn pick_files(&self, _: FilePickRequest) -> PickFuture {
            Box::pin(async {
                vec![PickedFile::new(
                    "notes.txt",
                    "text/plain",
                    nsh_core::ImageData::new(vec![b'a'; 50000]),
                )]
            })
        }
    }
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<Phone>());
    config.picker = Some(std::sync::Arc::new(Picker));
    let mut phone = {
        prepare_desktop_engine_config(&mut config);
        Headless::start(config)
    }
    .unwrap();
    phone.wait_for("id:chat-invite").unwrap();
    phone
        .wait_for_gone("id:chat-relay", std::time::Duration::from_secs(1))
        .unwrap();
    phone.set_clipboard(Some(ticket));
    phone.press("id:chat-paste").unwrap();
    phone.press("id:chat-connect").unwrap();
    phone.wait_for("id:chat-confirm").unwrap();
    desktop.wait_for("id:share-allow").unwrap();
    let desktop_screen = desktop.screen();
    let sas = desktop_screen
        .texts()
        .into_iter()
        .find(|s| {
            s.len() == 9
                && s.as_bytes()[4] == b' '
                && s.replace(' ', "").bytes().all(|b| b.is_ascii_hexdigit())
        })
        .unwrap();
    assert!(phone.screen().texts().contains(&sas));
    desktop.press("id:share-allow").unwrap();
    phone.press("id:chat-confirm").unwrap();
    phone
        .wait_for("id:chat-open-1 >> text:Received: desktop question")
        .unwrap();
    assert!(
        !phone
            .screen()
            .matches("id:chat-open-1 >> text:Claude Code")
            .unwrap()
    );
    phone
        .wait_for("id:chat-open-1 >> id:chat-agent-svg")
        .unwrap();
    run(&mut desktop, &mut phone);
    drop(phone);
    drop(desktop);
    drop(daemon);
    let _ = std::fs::remove_dir_all(&daemon_dir);
}

#[test]
#[ignore = "requires local relayd on 127.0.0.1:8080"]
fn mobile_sessions_share_workspace_skills_without_auto_sending() {
    with_mobile_session(
        "mobile-skills",
        false,
        |project| {
            let skill = project.join(".claude/skills/ship");
            std::fs::create_dir_all(&skill).unwrap();
            std::fs::write(
                skill.join("SKILL.md"),
                "---\nname: ship\ndescription: Deploy a release\n---\n",
            )
            .unwrap();
        },
        |desktop, phone| {
            desktop.press("id:sessions-open").unwrap();
            phone.press("id:chat-open-1").unwrap();
            phone.wait_for("id:chat-input").unwrap();
            phone.type_text("id:chat-input", "/dep").unwrap();
            phone.wait_for("Deploy a release").unwrap();
            assert_eq!(phone.screen().count("role:option").unwrap(), 1);
            phone
                .press("role:option[/ship — Deploy a release]")
                .unwrap();
            phone.wait_for("/ship ").unwrap();
            phone.type_text("id:chat-input", "staging").unwrap();
            phone.press("id:chat-send").unwrap();
            desktop.wait_for("Received: /ship staging").unwrap();
            phone.wait_for("Received: /ship staging").unwrap();
            desktop.press("id:remote-open").unwrap();
            desktop.on_dialog(|_| DialogAnswer::Press("Unpair".into()));
            desktop.press("id:share-device-disconnect-1").unwrap();
        },
    );
}

#[test]
#[ignore = "requires local relayd on 127.0.0.1:8080"]
fn mobile_sessions_share_a_workspace_and_stream_a_fake_agent_reply() {
    with_mobile_session("mobile-sessions", false, |_| {}, exercise_mobile_session);
}

#[test]
fn mobile_sessions_connect_directly_on_lan() {
    with_mobile_session(
        "mobile-direct",
        true,
        |_| {},
        |desktop, phone| {
            desktop.wait_for("id:share-devices").unwrap();
            desktop.wait_for("id:share-device-1").unwrap();
            desktop
                .wait_for("id:share-device-name-1 >> text:Peno Phone")
                .unwrap();
            desktop
                .wait_for("id:share-device-status-1 >> text:Connected")
                .unwrap();
            let desktop_name = desktop
                .screen()
                .match_texts("id:mobile-device-name")
                .unwrap()
                .join("");
            assert!(
                !desktop_name.is_empty(),
                "remote page should show the desktop display name"
            );
            desktop.press("id:share-device-alias-1").unwrap();
            desktop.wait_for("id:share-device-alias-input-1").unwrap();
            desktop.clear("id:share-device-alias-input-1").unwrap();
            desktop
                .type_text("id:share-device-alias-input-1", "Work phone")
                .unwrap();
            desktop.submit("id:share-device-alias-input-1").unwrap();
            desktop
                .wait_for("id:share-device-name-1 >> text:Work phone")
                .unwrap();
            // Only Claude has a session. The draft agent picker must still render every provider's SVG.
            phone.press("id:chat-new").unwrap();
            phone.wait_for("id:chat-options-pill").unwrap();
            phone.press("id:chat-options-pill").unwrap();
            phone.wait_for("id:chat-options-home").unwrap();
            phone.press("id:chat-options-agent").unwrap();
            for kind in nsh_app_peno::agent::provider::ALL_PROVIDERS {
                let svg = format!("id:chat-draft-agent-{} >> id:chat-agent-svg", kind.as_str());
                phone.wait_for(&svg).unwrap();
            }
            phone.press("id:chat-sheet-done").unwrap();
            phone
                .wait_for_gone("id:chat-options-sheet", std::time::Duration::from_secs(2))
                .unwrap();
            phone.back().unwrap();
            phone.press("id:chat-devices").unwrap();
            phone.wait_for("LAN direct · Connected").unwrap();
            assert!(
                phone.screen().shows(&desktop_name),
                "phone should use the desktop's reported name by default: {:?}",
                phone.screen().texts()
            );
            desktop.press("id:mobile-device-name-edit").unwrap();
            desktop.wait_for("id:mobile-device-name-input").unwrap();
            desktop.clear("id:mobile-device-name-input").unwrap();
            desktop
                .type_text("id:mobile-device-name-input", "Studio Mac")
                .unwrap();
            desktop.press("id:mobile-device-name-save").unwrap();
            desktop.wait_for("Studio Mac").unwrap();
            phone.wait_for("Studio Mac").unwrap();
            phone
            .wait_for("LAN-only pairing has no background notifications. Pair through a relay to enable push.")
            .unwrap();
            phone.back().unwrap();
            desktop.press("id:sessions-open").unwrap();
            desktop
                .wait_for_gone("id:remote-page", std::time::Duration::from_secs(2))
                .unwrap();
            phone.press("id:chat-open-1").unwrap();
            phone.wait_for("id:chat-input").unwrap();
            phone.type_text("id:chat-input", "direct question").unwrap();
            phone.press("id:chat-send").unwrap();
            desktop.wait_for("Received: direct question").unwrap();
            phone.wait_for("Received: direct question").unwrap();
            exercise_mobile_permissions(desktop, phone);
            desktop.press("id:remote-open").unwrap();
            desktop.wait_for("id:share-device-disconnect-1").unwrap();
            desktop
                .wait_for("id:share-device-name-1 >> text:Work phone")
                .unwrap();
            desktop.on_dialog(|_| DialogAnswer::Press("Cancel".into()));
            desktop.press("id:share-device-disconnect-1").unwrap();
            desktop.wait_for("id:share-device-1").unwrap();
            desktop.on_dialog(|_| DialogAnswer::Press("Unpair".into()));
            desktop.press("id:share-device-disconnect-1").unwrap();
            desktop
                .wait_for_gone("id:share-device-1", std::time::Duration::from_secs(5))
                .unwrap();
        },
    );
}

#[test]
fn mobile_unpair_from_phone_clears_desktop_device() {
    use std::time::Duration;
    with_mobile_session(
        "mobile-phone-unpair",
        true,
        |_| {},
        |desktop, phone| {
            desktop.wait_for("id:share-devices").unwrap();
            desktop.wait_for("id:share-device-1").unwrap();
            desktop
                .wait_for("id:share-device-status-1 >> text:Connected")
                .unwrap();
            phone.press("id:chat-devices").unwrap();
            phone.wait_for("id:chat-disconnect").unwrap();
            phone.on_dialog(|_| DialogAnswer::Press("Unpair".into()));
            phone.press("id:chat-disconnect").unwrap();
            phone.wait_for("id:chat-invite").unwrap();
            desktop
                .wait_for_gone("id:share-device-1", Duration::from_secs(5))
                .unwrap();
            desktop
                .wait_for("Pair once with a private pairing code. The phone reconnects automatically afterwards.")
                .unwrap();
        },
    );
}

fn exercise_mobile_permissions(desktop: &mut Headless, phone: &mut Headless) {
    use std::time::Duration;
    desktop.on_dialog(|_| DialogAnswer::Press("Enable Full access".into()));
    desktop.press("id:permission-select").unwrap();
    desktop.wait_for("Full access").unwrap();
    desktop.press("id:permission-option-full-access").unwrap();
    desktop.wait_for("Permissions: Full access").unwrap();
    phone
        .wait_for_gone("id:chat-permission-notice", Duration::from_secs(2))
        .unwrap();
    phone
        .type_text("id:chat-input", "continue from phone")
        .unwrap();
    phone.press("id:chat-send").unwrap();
    desktop.wait_for("Received: continue from phone").unwrap();
    phone.wait_for("Received: continue from phone").unwrap();
    phone.press("id:chat-options-pill").unwrap();
    phone.wait_for("id:chat-options-home").unwrap();
    phone.press("id:chat-options-permission").unwrap();
    phone.wait_for("id:chat-permission-ask").unwrap();
    phone.press("id:chat-permission-ask").unwrap();
    phone
        .wait_for_gone("id:chat-permission-ask", Duration::from_secs(2))
        .unwrap();
    phone.press("id:chat-sheet-done").unwrap();
    desktop
        .wait_for("Permissions: Default permissions")
        .unwrap();
    phone
        .wait_for_gone("id:chat-permission-notice", Duration::from_secs(3))
        .unwrap();
    phone.wait_for("id:chat-input").unwrap();
}

fn exercise_mobile_session(desktop: &mut Headless, phone: &mut Headless) {
    use std::time::Duration;
    phone.press("id:workspace-1").unwrap();
    phone
        .wait_for_gone("id:chat-open-1", Duration::from_secs(2))
        .unwrap();
    phone.press("id:workspace-1").unwrap();
    phone.wait_for("id:chat-open-1").unwrap();
    phone.press("id:chat-devices").unwrap();
    phone
        .wait_for("text:/This relay does not support background notifications/")
        .unwrap();
    phone.press("id:desktop-add").unwrap();
    phone.wait_for("id:add-invite").unwrap();
    phone.press("id:add-desktop-cancel").unwrap();
    phone
        .wait_for_gone("id:add-desktop-sheet", Duration::from_secs(2))
        .unwrap();
    phone.press("id:desktop-1").unwrap();
    phone
        .wait_for_within("id:chat-open-1", Duration::from_secs(12))
        .unwrap();
    desktop.wait_for("id:share-devices").unwrap();
    desktop.wait_for("id:share-device-1").unwrap();
    desktop
        .wait_for("id:share-device-name-1 >> text:Peno Phone")
        .unwrap();
    desktop
        .wait_for("id:share-device-status-1 >> text:Connected")
        .unwrap();
    let row_style = desktop
        .screen()
        .view_style("id:share-device-1")
        .unwrap()
        .expect("device row style");
    let background = row_style
        .background_color
        .expect("device row has a background");
    assert_eq!(
        background & 0xff,
        0xff,
        "device row background must be opaque over the transparent window"
    );
    assert!(
        row_style.border_widths.iter().any(|width| width.0 == 1.0),
        "paired devices use a hairline separator"
    );
    let disconnect_layout = desktop
        .screen()
        .layout("id:share-device-disconnect-1")
        .unwrap()
        .expect("disconnect button layout");
    assert!(
        disconnect_layout.bounds.size.height.0 < 34.0,
        "disconnect button uses the compact height inside the device row"
    );
    desktop.press("id:sessions-open").unwrap();
    desktop
        .wait_for_gone("id:remote-page", Duration::from_secs(2))
        .unwrap();
    phone.press("id:chat-open-1").unwrap();
    phone.wait_for("desktop question").unwrap();
    phone.wait_for("Received: desktop question").unwrap();
    phone.type_text("id:chat-input", "unsent draft").unwrap();
    phone
        .set_environment("Background", |e| {
            e.lifecycle = nsh_core::platform::Lifecycle::Background
        })
        .unwrap();
    phone
        .set_environment("Foreground", |e| {
            e.lifecycle = nsh_core::platform::Lifecycle::Active
        })
        .unwrap();
    phone.wait_for("unsent draft").unwrap();
    phone.clear("id:chat-input").unwrap();
    phone.on_dialog(|_| DialogAnswer::TypeAndPress {
        text: "Renamed from phone".into(),
        button: "Rename".into(),
    });
    phone.press("id:chat-more").unwrap();
    phone.wait_for("id:chat-rename").unwrap();
    phone.press("id:chat-rename").unwrap();
    phone.wait_for("Renamed from phone").unwrap();
    desktop.wait_for("Renamed from phone").unwrap();
    // Follow-ups go to the same desktop session; the phone can resolve the approval.
    phone.press("id:chat-options-pill").unwrap();
    phone.wait_for("id:chat-options-home").unwrap();
    phone.press("id:chat-options-permission").unwrap();
    phone.wait_for("id:chat-permission-ask").unwrap();
    phone.press("id:chat-permission-ask").unwrap();
    phone
        .wait_for_gone("id:chat-permission-ask", std::time::Duration::from_secs(2))
        .unwrap();
    phone.press("id:chat-sheet-done").unwrap();
    phone
        .type_text("id:chat-input", "please write note.txt")
        .unwrap();
    phone.press("id:chat-send").unwrap();
    desktop.wait_for("Approval required").unwrap();
    phone.wait_for("Approval required · Claude Code").unwrap();
    phone.wait_for("id:chat-deny").unwrap();
    phone.press("id:chat-deny").unwrap();
    phone.wait_for("Okay, cancelled the write.").unwrap();
    exercise_mobile_permissions(desktop, phone);
    phone.back().unwrap();
    phone
        .wait_until("session list refreshed", Duration::from_secs(5), |screen| {
            screen.enabled("id:chat-new").unwrap_or(false)
        })
        .unwrap();
    phone.press("id:chat-new").unwrap();
    phone.wait_for("id:chat-input").unwrap();
    phone
        .type_text("id:chat-input", "from the phone: slow")
        .unwrap();
    phone.press("id:chat-send").unwrap();
    phone.wait_for("Working… · Claude Code").unwrap();
    phone
        .type_text("id:chat-input", "queued follow-up")
        .unwrap();
    phone.press("id:chat-send").unwrap();
    phone
        .wait_for("id:chat-queued >> text:Queued for next turn · 1")
        .unwrap();
    phone
        .wait_for("id:chat-queued >> text:queued follow-up")
        .unwrap();
    phone.wait_for("Received: from the phone: slow").unwrap();
    phone.wait_for("Received: queued follow-up").unwrap();
    desktop.wait_for("id:session-more-2").unwrap();
    phone.back().unwrap();
    phone
        .wait_for("id:chat-open-2 >> text:Received: queued follow-up")
        .unwrap();
    phone.press("id:chat-open-2").unwrap();
    phone.wait_for("from the phone: slow").unwrap();
    phone.wait_for("Received: queued follow-up").unwrap();
    phone.wait_for("text:/.* · Claude Code$/").unwrap();
    phone
        .wait_for_gone("id:chat-stop", Duration::from_secs(2))
        .unwrap();
    phone.press("id:chat-attach").unwrap();
    phone.press("id:chat-pick-files").unwrap();
    phone.wait_for("notes.txt").unwrap();
    phone.press("label:Remove attachment notes.txt").unwrap();
    phone
        .wait_for_gone("notes.txt", Duration::from_secs(2))
        .unwrap();
    phone.press("id:chat-attach").unwrap();
    phone.press("id:chat-pick-files").unwrap();
    phone.wait_for("notes.txt").unwrap();
    phone.press("id:chat-send").unwrap();
    phone
        .wait_for("label:File details notes.txt >> text:49 KB")
        .unwrap();
    desktop.press("id:remote-open").unwrap();
    desktop.on_dialog(|_| DialogAnswer::Press("Unpair".into()));
    desktop.press("id:share-device-disconnect-1").unwrap();
    phone.wait_for("id:chat-connect").unwrap();
    assert!(!phone.screen().texts().contains(&"from the phone"));
    assert!(!phone.screen().texts().contains(&"queued follow-up"));
}

#[test]
fn agent_disclosure_covers_the_header_but_not_the_enable_switch() -> Result<(), String> {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _, _) = start_app_with_os("agent-row", Some(nsh_core::platform::Os::MacOs));
    app.wait_for("id:settings-open")?;
    app.press("id:settings-open")?;
    app.press("id:settings-nav-agents")?;
    let header = "id:agent-header-pi";
    let disclosure = "id:agent-launch-pi";
    let switch = "id:agent-toggle-pi";
    let chevron = "id:agent-chevron-pi";
    app.wait_for(header)?;
    let screen = app.screen();
    let bounds = |id| screen.layout(id).unwrap().unwrap().bounds;
    assert_eq!(bounds(disclosure), bounds(header));
    assert!(bounds(switch).right() < bounds(chevron).origin.x);
    for id in [switch, chevron] {
        assert!((bounds(id).center().y.0 - bounds(header).center().y.0).abs() <= 0.5);
    }
    assert_eq!(
        screen.press_target(chevron)?,
        screen.press_target(disclosure)?
    );
    assert_ne!(
        screen.press_target(switch)?,
        screen.press_target(disclosure)?
    );
    let rest = screen.view_style(header)?.unwrap().background_color;
    app.hover(chevron)?;
    app.wait_until(
        "whole header hover",
        std::time::Duration::from_secs(2),
        |screen| screen.view_style(header).unwrap().unwrap().background_color != rest,
    )?;
    app.press(chevron)?;
    app.wait_for("id:agent-launch-command-pi")?;
    app.press(switch)?;
    app.wait_for("id:agent-header-pi >> text:Disabled")?;
    assert_eq!(
        app.screen()
            .accessibility(Some(disclosure))?
            .unwrap()
            .expanded,
        Some(true)
    );
    app.press("id:agent-header-pi >> text:Disabled")?;
    app.wait_for_gone(
        "id:agent-launch-command-pi",
        std::time::Duration::from_secs(2),
    )?;
    app.press(switch)?;
    app.wait_for("id:agent-header-pi >> text:Detected")?;
    assert_eq!(
        app.screen()
            .accessibility(Some(disclosure))?
            .unwrap()
            .expanded,
        Some(false)
    );
    Ok(())
}

#[test]
fn settings_shows_detected_agents_and_disabling_hides_from_composer() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("settings");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    // Open Settings: all three fake CLIs are detected locally.
    app.press("id:settings-open").unwrap();
    app.press("id:settings-nav-agents").unwrap();
    app.wait_for("Local Agents").unwrap();
    app.wait_for("Detected").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .all(|t| *t != "Done" && *t != "完成"),
        "settings changes apply immediately without a Done button: {:?}",
        app.screen().texts()
    );
    // Settings opens as its own window, so the main workspace stays on screen.
    assert!(
        app.screen().texts().contains(&"New Session"),
        "main workspace should stay visible behind the settings window"
    );
    let texts = app.screen().texts();
    assert!(texts.contains(&"Claude Code"), "{texts:?}");
    assert!(texts.contains(&"Pi"), "{texts:?}");
    assert!(texts.contains(&"Codex"), "{texts:?}");
    assert!(texts.iter().all(|t| *t != "Not detected"), "{texts:?}");
    app.wait_for("fake-claude 1.4.2 (Claude Code)").unwrap();
    app.wait_for("fake-pi 0.30.1").unwrap();
    app.wait_for("codex-cli 0.174.0").unwrap();
    app.wait_for("fake-qoder 2.1.0").unwrap();
    app.wait_for("codebuddy 3.4.5").unwrap();
    app.wait_for("Antigravity").unwrap();
    app.wait_for("1.6.2").unwrap();
    app.wait_for("text:Default configuration").unwrap();
    app.wait_for("id:default-config-select").unwrap();

    // Disable Pi, close Settings, and confirm it cannot be selected in the composer.
    app.press("id:agent-toggle-pi").unwrap();
    app.wait_for("Disabled").unwrap();
    app.press("id:settings-close").unwrap();
    app.wait_for_gone("id:settings-nav-agents", std::time::Duration::from_secs(2))
        .unwrap();

    open_session_picker(&mut app);
    app.wait_for("id:agent-option-codex").unwrap();
    app.wait_for_gone("id:agent-option-pi", std::time::Duration::from_secs(2))
        .unwrap();
    app.press_key("escape").unwrap();

    // Re-enable Pi in Settings; it becomes selectable again.
    app.press("id:settings-open").unwrap();
    app.press("id:settings-nav-agents").unwrap();
    app.wait_for("Local Agents").unwrap();
    app.press("id:agent-toggle-pi").unwrap();
    app.press("id:settings-close").unwrap();
    app.wait_for_gone("id:settings-nav-agents", std::time::Duration::from_secs(2))
        .unwrap();
    open_session_picker(&mut app);
    choose_agent_default(&mut app, "pi");
    wait_for_picker(&mut app, "Agent: Pi");
}

#[cfg(unix)]
#[test]
fn agent_launch_overrides_persist_and_apply_to_sessions() {
    use std::os::unix::fs::PermissionsExt;
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = temp_dir("launch-override");
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let wrapper = data_dir.join("custom-claude");
    let wrapper_log = data_dir.join("wrapper.log");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nprintf '%s|%s\\n' \"$*\" \"$NSH_LAUNCH_TEST\" >> \"{}\"\nexec \"{}\" \"$@\"\n",
            wrapper_log.display(),
            fake_claude().display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    configure_fake_agents();
    unsafe {
        std::env::set_var("NSH_GIT_BIN", fake_git());
        std::env::set_var("NSH_PENO_HOME", &data_dir);
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::remove_var("NSH_FAKE_CLAUDE_LOG");
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
    }
    let mut config = app_config();
    config.viewport = Size {
        width: px(1180.0),
        height: px(780.0),
    };
    config.data_dir = Some(data_dir.to_path_buf());
    let mut app = {
        prepare_desktop_engine_config(&mut config);
        Headless::start(config)
    }
    .expect("start headless app");
    app.on_open_dialog(vec![project]).unwrap();
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    app.press("id:settings-open").unwrap();
    app.press("id:settings-nav-agents").unwrap();
    app.wait_for("Local Agents").unwrap();
    app.press("id:agent-launch-claude").unwrap();
    app.wait_for("Arguments").unwrap();
    app.clear("id:agent-launch-command-claude").unwrap();
    app.type_text(
        "id:agent-launch-command-claude",
        &format!("{} --custom-flag", wrapper.display()),
    )
    .unwrap();
    app.clear("id:agent-launch-args-claude").unwrap();
    app.type_text("id:agent-launch-args-claude", "--custom-arg extra")
        .unwrap();
    app.clear("id:agent-launch-env-claude").unwrap();
    app.type_text(
        "id:agent-launch-env-claude",
        "NSH_LAUNCH_TEST=from-settings",
    )
    .unwrap();
    app.press("id:agent-launch-effort-claude").unwrap();
    app.wait_for("id:agent-launch-effort-option-claude-high")
        .unwrap();
    choose_option(&mut app, "id:agent-launch-effort-option-claude-high");
    app.press("id:settings-close").unwrap();
    app.wait_for_gone("id:settings-nav-agents", std::time::Duration::from_secs(2))
        .unwrap();
    app.press("id:workspace-new-session-0").unwrap();
    app.wait_for("New Session").unwrap();

    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();

    let state = wait_for_state_text(&data_dir, "--custom-flag");
    assert!(state.contains("\"agent_launch\""), "{state}");
    assert!(state.contains("--custom-flag"), "{state}");
    assert!(state.contains("--custom-arg extra"), "{state}");
    assert!(state.contains("NSH_LAUNCH_TEST=from-settings"), "{state}");
    assert!(state.contains("\"effort\": \"high\""), "{state}");
    let logged = std::fs::read_to_string(&wrapper_log).expect("wrapper invoked");
    assert!(
        logged.lines().any(|line| {
            line.starts_with("--custom-flag ")
                && line.contains("--effort high")
                && line.contains("--custom-arg extra")
                && line.contains("--model sonnet")
                && line.ends_with("|from-settings")
        }),
        "custom command prefix and env override should reach the process: {logged}"
    );
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn disabled_agent_persists_across_restarts() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = temp_dir("settings-data");
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    configure_fake_agents();
    unsafe {
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::remove_var("NSH_FAKE_CLAUDE_LOG");
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
    }
    let start = || {
        let mut config = app_config();
        config.viewport = Size {
            width: px(1180.0),
            height: px(780.0),
        };
        config.data_dir = Some(data_dir.to_path_buf());
        prepare_desktop_engine_config(&mut config);
        Headless::start(config).expect("start headless app")
    };

    {
        let mut app = start();
        app.on_open_dialog(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        app.press("id:settings-open").unwrap();
        app.press("id:settings-nav-agents").unwrap();
        app.wait_for("Local Agents").unwrap();
        app.press("id:agent-toggle-pi").unwrap();
        app.wait_for("Disabled").unwrap();
    }
    let state = wait_for_state_where(&data_dir, "pi disabled", |state| {
        serde_json::from_str::<serde_json::Value>(state)
            .ok()
            .is_some_and(|value| {
                value["disabled_agents"]
                    .as_array()
                    .is_some_and(|agents| agents.iter().any(|agent| agent == "pi"))
            })
    });
    assert!(state.contains("\"disabled_agents\""), "{state}");
    assert!(state.contains("\"pi\""), "{state}");

    {
        let mut app = start();
        app.wait_for("New Session").unwrap();
        open_session_picker(&mut app);
        app.wait_for("id:agent-option-codex").unwrap();
        app.wait_for_gone("id:agent-option-pi", std::time::Duration::from_secs(2))
            .unwrap();
    }
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn default_agent_for_new_sessions_can_be_set_and_persists() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = temp_dir("default-data");
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    configure_fake_agents();
    unsafe {
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::remove_var("NSH_FAKE_CLAUDE_LOG");
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
    }
    let start = || {
        let mut config = app_config();
        config.viewport = Size {
            width: px(1180.0),
            height: px(780.0),
        };
        config.data_dir = Some(data_dir.to_path_buf());
        prepare_desktop_engine_config(&mut config);
        Headless::start(config).expect("start headless app")
    };

    {
        let mut app = start();
        app.on_open_dialog(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();

        app.press("id:settings-open").unwrap();
        app.press("id:settings-nav-agents").unwrap();
        app.wait_for("text:Default configuration").unwrap();
        app.press("id:default-config-select").unwrap();
        app.press("id:default-agent-pi").unwrap();
        app.press_key("escape").unwrap();
        app.press("id:settings-close").unwrap();
        app.wait_for_gone("id:settings-nav-agents", std::time::Duration::from_secs(2))
            .unwrap();

        // The existing session keeps its agent; only new sessions use the default.
        wait_for_picker(&mut app, "Agent: Claude Code");
        app.press("id:workspace-new-session-0").unwrap();
        wait_for_picker(&mut app, "Agent: Pi");
    }
    let state = wait_for_state_text(&data_dir, "\"default_agent\": \"pi\"");
    assert!(state.contains("\"default_agent\": \"pi\""), "{state}");

    {
        let mut app = start();
        // A fresh session in the restored workspace starts on the saved default agent.
        wait_for_picker(&mut app, "Agent: Pi");
    }
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn default_model_for_new_sessions_follows_agent_and_persists() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = temp_dir("default-model-data");
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let pi_log = temp_log("default-model-pi");
    let _ = std::fs::remove_file(&pi_log);
    configure_fake_agents();
    unsafe {
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::remove_var("NSH_FAKE_CLAUDE_LOG");
        std::env::set_var("NSH_FAKE_PI_LOG", &pi_log);
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
        std::env::remove_var("NSH_FAKE_ACP_LOG");
        std::env::remove_var("NSH_FAKE_TITLE_FAIL");
    }
    let start = || {
        let mut config = app_config();
        config.viewport = Size {
            width: px(1180.0),
            height: px(780.0),
        };
        config.data_dir = Some(data_dir.to_path_buf());
        prepare_desktop_engine_config(&mut config);
        Headless::start(config).expect("start headless app")
    };

    {
        let mut app = start();
        app.on_open_dialog(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();

        app.press("id:settings-open").unwrap();
        app.press("id:settings-nav-agents").unwrap();
        app.wait_for("text:Default configuration").unwrap();
        app.press("id:default-config-select").unwrap();
        app.wait_for("Haiku").unwrap();
        app.press("id:default-model-option-haiku").unwrap();
        app.wait_for("Claude Code · Haiku · Default").unwrap();
        app.press("id:settings-close").unwrap();
        app.wait_for_gone("id:settings-nav-agents", std::time::Duration::from_secs(2))
            .unwrap();

        // Existing sessions keep the provider default; new sessions use the configured default.
        wait_for_picker(&mut app, "Model: Sonnet");
        app.press("id:workspace-new-session-0").unwrap();
        wait_for_picker(&mut app, "Model: Haiku");

        // The model options follow the selected default agent.
        app.press("id:settings-open").unwrap();
        app.press("id:settings-nav-agents").unwrap();
        app.wait_for("text:Default configuration").unwrap();
        app.press("id:default-config-select").unwrap();
        app.press("id:default-agent-pi").unwrap();
        app.wait_for("Fake Pi Two").unwrap();
        assert!(
            app.screen().texts().iter().all(|t| *t != "Sonnet"),
            "Claude models should not appear for Pi: {:?}",
            app.screen().texts()
        );
        app.press("id:default-model-option-fake/fake-pi-two")
            .unwrap();
        app.wait_for("Pi · Fake Pi Two · Default").unwrap();
        app.press("id:settings-close").unwrap();
        app.wait_for_gone("id:settings-nav-agents", std::time::Duration::from_secs(2))
            .unwrap();

        app.press("id:workspace-new-session-0").unwrap();
        wait_for_picker(&mut app, "Agent: Pi");
        wait_for_picker(&mut app, "Model: Fake Pi Two");
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake pi.").unwrap();
        app.wait_for("Idle · $0.001").unwrap();
    }
    let state = wait_for_state_text(&data_dir, "fake-pi-two");
    assert!(state.contains("\"default_models\""), "{state}");
    assert!(state.contains("\"default_agent\": \"pi\""), "{state}");
    assert!(state.contains("fake-pi-two"), "{state}");
    assert!(state.contains("sonnet"), "{state}");
    let logged = std::fs::read_to_string(&pi_log).unwrap_or_default();
    assert!(
        logged
            .lines()
            .any(|line| line.contains("\"control\": \"set_model\"")
                && line.contains("\"provider\": \"fake\"")
                && line.contains("\"modelId\": \"fake-pi-two\"")),
        "new Pi session should apply the default model: {logged}"
    );

    {
        let mut app = start();
        app.wait_for("Hello").unwrap();
        app.press("id:workspace-new-session-0").unwrap();
        wait_for_picker(&mut app, "Agent: Pi");
        wait_for_picker(&mut app, "Model: Fake Pi Two");
    }
    let _ = std::fs::remove_dir_all(&data_dir);
    let _ = std::fs::remove_file(&pi_log);
}

#[test]
fn default_thinking_and_permission_for_new_sessions_persist() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = temp_dir("default-thinking-permission");
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let claude_log = temp_log("default-thinking-permission");
    let _ = std::fs::remove_file(&claude_log);
    configure_fake_agents();
    unsafe {
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::set_var("NSH_FAKE_CLAUDE_LOG", &claude_log);
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
        std::env::remove_var("NSH_FAKE_ACP_LOG");
        std::env::remove_var("NSH_FAKE_TITLE_FAIL");
    }
    let start = || {
        let mut config = app_config();
        config.viewport = Size {
            width: px(1180.0),
            height: px(780.0),
        };
        config.data_dir = Some(data_dir.to_path_buf());
        prepare_desktop_engine_config(&mut config);
        Headless::start(config).expect("start headless app")
    };

    {
        let mut app = start();
        app.on_open_dialog(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();

        app.press("id:settings-open").unwrap();
        app.press("id:settings-nav-agents").unwrap();
        app.wait_for("text:Default configuration").unwrap();
        app.wait_for("text:Auto-review").unwrap();
        app.press("id:default-config-select").unwrap();
        app.press("id:model-effort-trigger-__default__").unwrap();
        app.wait_for("id:model-effort-menu-__default__").unwrap();
        app.wait_for("id:effort-option-high").unwrap();
        app.press("id:effort-option-high").unwrap();
        app.wait_for("Claude Code · Default model · High").unwrap();
        app.press("id:default-permission-select").unwrap();
        app.wait_for("id:default-permission-option-full-access")
            .unwrap();
        app.press("id:default-permission-option-full-access")
            .unwrap();
        app.wait_for("Full access").unwrap();
        app.press("id:settings-close").unwrap();
        app.wait_for_gone("id:settings-nav-agents", std::time::Duration::from_secs(2))
            .unwrap();

        // A refreshed draft uses the configured thinking level and permission mode.
        app.press("id:workspace-new-session-0").unwrap();
        wait_for_picker(&mut app, "Thinking: High");
        app.wait_for("Permissions: Full access").unwrap();
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake claude.").unwrap();
    }
    let state = wait_for_state_text(&data_dir, "\"full-access\"");
    assert!(state.contains("\"default_permission_modes\""), "{state}");
    assert!(state.contains("\"full-access\""), "{state}");
    assert!(state.contains("\"effort\": \"high\""), "{state}");
    let logged = std::fs::read_to_string(&claude_log).unwrap_or_default();
    assert!(
        logged
            .lines()
            .any(|line| line.contains("\"--effort\"") && line.contains("\"high\"")),
        "default thinking should reach launch args: {logged}"
    );
    assert!(
        logged
            .lines()
            .any(|line| line.contains("\"--permission-mode\", \"bypassPermissions\"")),
        "default permission should reach launch args: {logged}"
    );

    {
        let mut app = start();
        app.wait_for("Hello").unwrap();
        app.press("id:workspace-new-session-0").unwrap();
        wait_for_picker(&mut app, "Thinking: High");
        app.wait_for("Permissions: Full access").unwrap();
        app.press("id:settings-open").unwrap();
        app.press("id:settings-nav-agents").unwrap();
        app.wait_for("text:Default configuration").unwrap();
        app.press("id:default-config-select").unwrap();
        app.wait_for("id:model-effort-trigger-__default__").unwrap();
        app.press("id:model-effort-trigger-__default__").unwrap();
        app.wait_for("id:model-effort-menu-__default__").unwrap();
        app.wait_for("id:effort-option-high").unwrap();
        app.press_key("escape").unwrap();
        app.wait_for_gone(
            "id:model-effort-menu-__default__",
            std::time::Duration::from_secs(2),
        )
        .unwrap();
        app.press_key("escape").unwrap();
        app.wait_for_gone("id:session-config-panel", std::time::Duration::from_secs(2))
            .unwrap();
        app.press("id:default-permission-select").unwrap();
        app.wait_for("id:default-permission-option-full-access")
            .unwrap();
        app.press_key("escape").unwrap();
    }
    let _ = std::fs::remove_dir_all(&data_dir);
    let _ = std::fs::remove_file(&claude_log);
}

#[test]
fn default_config_selects_model_and_thinking_together() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("default-config-composite");
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    app.press("id:settings-open").unwrap();
    app.press("id:settings-nav-agents").unwrap();
    app.wait_for("text:Default configuration").unwrap();
    app.press("id:default-config-select").unwrap();
    app.wait_for("id:model-effort-trigger-sonnet").unwrap();
    app.press("id:model-effort-trigger-sonnet").unwrap();
    app.wait_for("id:model-effort-menu-sonnet").unwrap();
    app.wait_for("id:effort-option-high").unwrap();
    // The flyout clears the panel it belongs to.
    let bounds = |id: &str| app.screen().layout(id).unwrap().unwrap().bounds;
    let panel = bounds("id:session-config-panel");
    let menu = bounds("id:model-effort-menu-sonnet");
    assert!(
        menu.origin.x >= panel.right() || menu.right() <= panel.origin.x,
        "{menu:?} overlaps {panel:?}"
    );
    app.press("id:effort-option-high").unwrap();
    app.wait_for("Claude Code · Sonnet · High").unwrap();
    app.press("id:settings-close").unwrap();
    app.wait_for_gone("id:settings-nav-agents", std::time::Duration::from_secs(2))
        .unwrap();

    app.press("id:workspace-new-session-0").unwrap();
    wait_for_picker(&mut app, "Model: Sonnet");
    wait_for_picker(&mut app, "Thinking: High");
}

/// Refreshes a provider's model catalog from a second daemon client, as a
/// background load finishing while the picker is open would.
fn refresh_models_from_another_client(provider: &str) {
    use nsh_app_peno::agent::provider::ProviderKind;
    use peno_daemon::local::{DesktopMessage, connect_or_spawn_blocking};
    use std::io::{BufRead, BufReader, Write};

    let dir = std::path::PathBuf::from(std::env::var_os("NSH_PENO_DAEMON_DIR").unwrap());
    let (mut stream, token) = connect_or_spawn_blocking(&dir).unwrap();
    let call = DesktopMessage::Call {
        id: 1,
        method: "refresh_agent_models".to_owned(),
        args: serde_json::json!({ "provider": ProviderKind::from_name(provider).unwrap() }),
    };
    for message in [DesktopMessage::Hello { token }, call] {
        writeln!(stream, "{}", serde_json::to_string(&message).unwrap()).unwrap();
    }
    let mut lines = BufReader::new(stream).lines();
    assert!(lines.any(|line| line.unwrap().contains("\"call_result\"")));
}

/// A catalog update that leaves the models alone must not close the open
/// thinking-level flyout or replace its rows: a press on either is lost.
#[test]
fn thinking_level_flyout_survives_a_model_catalog_update() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("effort-rows-stable");
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    app.press("id:settings-open").unwrap();
    app.press("id:settings-nav-agents").unwrap();
    app.wait_for("text:Default configuration").unwrap();
    app.press("id:default-config-select").unwrap();
    app.wait_for("3 models").unwrap();
    app.press("id:model-effort-trigger-sonnet").unwrap();
    app.wait_for("id:effort-option-high").unwrap();
    let row = app.screen().press_target("id:effort-option-high").unwrap();

    refresh_models_from_another_client("claude");
    app.wait(std::time::Duration::from_secs(2)).unwrap();

    assert_eq!(
        app.screen()
            .press_target("id:effort-option-high")
            .expect("the flyout stays open"),
        row
    );
    app.press("id:effort-option-high").unwrap();
    app.wait_for("Claude Code · Sonnet · High").unwrap();
}

#[test]
fn settings_model_refresh_forces_probe_and_updates_default_models() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("model-refresh-ui");
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    unsafe {
        std::env::set_var("NSH_FAKE_PI_MODELS", "fake-pi-one");
    }

    app.press("id:settings-open").unwrap();
    app.press("id:settings-nav-agents").unwrap();
    app.wait_for("Local Agents").unwrap();
    app.press("id:agent-launch-pi").unwrap();
    app.wait_for("id:agent-models-refresh-pi").unwrap();
    app.wait_for("id:agent-models-status-pi").unwrap();

    app.press("id:default-config-select").unwrap();
    app.press("id:default-agent-pi").unwrap();
    app.wait_for("text:fake-pi-one").unwrap();
    app.press_key("escape").unwrap();

    unsafe {
        std::env::set_var("NSH_FAKE_PI_MODELS", "fake-pi-two");
    }
    app.press("id:agent-models-refresh-pi").unwrap();
    app.press("id:default-config-select").unwrap();
    app.wait_for("text:fake-pi-two").unwrap();
    app.wait_for("1 models available").unwrap();
    app.press_key("escape").unwrap();

    unsafe {
        std::env::remove_var("NSH_FAKE_PI_MODELS");
    }
}

#[test]
fn switching_agent_applies_configured_default_model() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = temp_dir("switch-default-model");
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    configure_fake_agents();
    unsafe {
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::remove_var("NSH_FAKE_CLAUDE_LOG");
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
        std::env::remove_var("NSH_FAKE_ACP_LOG");
    }
    let mut config = app_config();
    config.viewport = Size {
        width: px(1180.0),
        height: px(780.0),
    };
    config.data_dir = Some(data_dir.to_path_buf());
    let mut app = {
        prepare_desktop_engine_config(&mut config);
        Headless::start(config)
    }
    .expect("start headless app");

    app.on_open_dialog(vec![project]).unwrap();
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    app.press("id:settings-open").unwrap();
    app.press("id:settings-nav-agents").unwrap();
    app.wait_for("text:Default configuration").unwrap();
    app.press("id:default-config-select").unwrap();
    app.press("id:default-agent-pi").unwrap();
    app.wait_for("Fake Pi Two").unwrap();
    app.press("id:default-model-option-fake/fake-pi-two")
        .unwrap();
    app.wait_for("Pi · Fake Pi Two · Default").unwrap();
    app.press("id:settings-close").unwrap();
    app.wait_for_gone("id:settings-nav-agents", std::time::Duration::from_secs(2))
        .unwrap();

    // The existing Claude session switches to Pi with Pi's configured default.
    open_session_picker(&mut app);
    choose_agent_default(&mut app, "pi");
    wait_for_picker(&mut app, "Agent: Pi");
    wait_for_picker(&mut app, "Model: Fake Pi Two");

    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn model_catalog_is_shared_across_sessions_and_persisted() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = temp_dir("model-catalog-data");
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log = temp_log("model-catalog-claude");
    let _ = std::fs::remove_file(&log);
    configure_fake_agents();
    unsafe {
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::set_var("NSH_FAKE_CLAUDE_LOG", &log);
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
        std::env::remove_var("NSH_FAKE_ACP_LOG");
        std::env::remove_var("NSH_FAKE_TITLE_FAIL");
    }
    let start = || {
        let mut config = app_config();
        config.viewport = Size {
            width: px(1180.0),
            height: px(780.0),
        };
        config.data_dir = Some(data_dir.to_path_buf());
        prepare_desktop_engine_config(&mut config);
        Headless::start(config).expect("start headless app")
    };
    let process_count = |log: &std::path::Path| {
        std::fs::read_to_string(log)
            .unwrap_or_default()
            .lines()
            .filter(|line| line.contains("\"argv\""))
            .count()
    };

    {
        let mut app = start();
        app.on_open_dialog(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        open_session_picker(&mut app);
        app.wait_for("id:model-option-sonnet").unwrap();
        app.press_key("escape").unwrap();
        app.wait_for_gone("id:session-config-panel", std::time::Duration::from_secs(2))
            .unwrap();
        assert_eq!(
            process_count(&log),
            1,
            "first session prefetches the shared catalog once"
        );

        app.press("id:workspace-new-session-0").unwrap();
        wait_for_picker(&mut app, "Model: Sonnet");
        open_session_picker(&mut app);
        app.wait_for("id:model-option-sonnet").unwrap();
        app.press_key("escape").unwrap();
        assert_eq!(
            process_count(&log),
            1,
            "second session reuses the shared catalog without probing"
        );
    }
    let state = wait_for_state_where(&data_dir, "agent model catalog saved", |state| {
        serde_json::from_str::<serde_json::Value>(state)
            .ok()
            .is_some_and(|value| {
                value["agent_model_catalogs"]
                    .as_object()
                    .is_some_and(|catalogs| !catalogs.is_empty())
            })
    });
    assert!(state.contains("\"agent_model_catalogs\""), "{state}");
    assert!(state.contains("sonnet"), "{state}");

    let _ = std::fs::remove_file(&log);
    {
        let mut app = start();
        app.wait_for("New Session").unwrap();
        app.press("id:workspace-new-session-0").unwrap();
        wait_for_picker(&mut app, "Model: Sonnet");
        open_session_picker(&mut app);
        app.wait_for("id:model-option-sonnet").unwrap();
        app.press_key("escape").unwrap();
    }
    assert_eq!(
        process_count(&log),
        0,
        "persisted catalog opens warm without re-probing"
    );
    let _ = std::fs::remove_dir_all(&data_dir);
    let _ = std::fs::remove_file(&log);
}

#[test]
fn appearance_setting_switches_and_persists() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = temp_dir("appearance");
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    configure_fake_agents();
    unsafe {
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::remove_var("NSH_FAKE_CLAUDE_LOG");
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
    }
    let mut config = app_config();
    config.viewport = Size {
        width: px(1180.0),
        height: px(780.0),
    };
    config.data_dir = Some(data_dir.to_path_buf());
    let storage = nsh_testing::MemoryStorage::new([]);
    config.storage = Some(storage.clone());
    prepare_desktop_engine_config(&mut config);
    let mut app = Headless::start(config).expect("start headless app");
    app.on_open_dialog(vec![project]).unwrap();
    app.wait_for("Open Folder").unwrap();
    app.press("id:settings-open").unwrap();
    app.press("id:settings-nav-appearance").unwrap();
    app.wait_for("Theme").unwrap();
    assert!(
        app.screen().texts().iter().all(|t| *t != "Preview"),
        "appearance should not show a separate preview card: {:?}",
        app.screen().texts()
    );
    app.press("id:appearance-dark").unwrap();
    app.press("id:appearance-light").unwrap();
    app.press("id:appearance-dark").unwrap();
    app.press("id:settings-close").unwrap();
    app.wait_for_gone(
        "id:settings-nav-appearance",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    assert_eq!(storage.entries()["desktop_ui_theme_v1"], "dark");
    let state = wait_for_state_text(&data_dir, "\"theme\": \"dark\"");
    let value: serde_json::Value = serde_json::from_str(&state).unwrap();
    assert_eq!(value["theme"], "dark", "{state}");
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn language_switching_and_auto_persist() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = temp_dir("language");
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    configure_fake_agents();
    unsafe {
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::remove_var("NSH_FAKE_CLAUDE_LOG");
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
    }
    // UI preferences live in local Storage, not the incoming daemon snapshot.
    let storage = nsh_testing::MemoryStorage::new([]);
    let start = || {
        let mut config = app_config();
        config.viewport = Size {
            width: px(1180.0),
            height: px(780.0),
        };
        config.data_dir = Some(data_dir.to_path_buf());
        config.storage = Some(storage.clone());
        prepare_desktop_engine_config(&mut config);
        Headless::start(config).expect("start headless app")
    };
    {
        let mut app = start();
        app.on_open_dialog(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("id:settings-open").unwrap();
        app.wait_for("Settings").unwrap();
        app.press("id:language-select").unwrap();
        choose_option(&mut app, "id:language-zh");
        app.press("id:settings-nav-agents").unwrap();
        app.wait_for("text:默认配置").unwrap();
        assert!(app.screen().texts().contains(&"设置"));
        app.press("id:settings-close").unwrap();
        app.wait_for_gone("id:settings-nav-agents", std::time::Duration::from_secs(2))
            .unwrap();
        app.wait_for("打开文件夹").unwrap();

        app.press("id:settings-open").unwrap();
        app.press("id:language-select").unwrap();
        choose_option(&mut app, "id:language-en");
        app.press("id:settings-nav-agents").unwrap();
        app.wait_for("text:Default configuration").unwrap();
        app.press("id:settings-close").unwrap();
        app.wait_for_gone("id:settings-nav-agents", std::time::Duration::from_secs(2))
            .unwrap();
        app.wait_for("Open Folder").unwrap();

        app.press("id:settings-open").unwrap();
        app.press("id:language-select").unwrap();
        choose_option(&mut app, "id:language-zh");
        app.press("id:settings-nav-agents").unwrap();
        app.wait_for("text:默认配置").unwrap();
    }
    assert_eq!(storage.entries()["desktop_ui_language_v1"], "zh");
    let state = wait_for_state_text(&data_dir, "\"language\": \"zh\"");
    let value: serde_json::Value = serde_json::from_str(&state).unwrap();
    assert_eq!(value["language"], "zh", "{state}");

    {
        let mut app = start();
        app.wait_for("打开文件夹").unwrap();
        app.press("id:settings-open").unwrap();
        app.press("id:language-select").unwrap();
        choose_option(&mut app, "id:language-auto");
        app.press("id:settings-nav-agents").unwrap();
        app.wait_for("text:Default configuration").unwrap();
    }
    assert_eq!(storage.entries()["desktop_ui_language_v1"], "auto");
    let state = wait_for_state_text(&data_dir, "\"language\": \"auto\"");
    let value: serde_json::Value = serde_json::from_str(&state).unwrap();
    assert_eq!(value["language"], "auto", "{state}");
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn prevent_sleep_setting_toggles_helper_and_persists() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = temp_dir("prevent-sleep");
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let log = temp_log("keep-awake");
    let _ = std::fs::remove_file(&log);
    configure_fake_agents();
    unsafe {
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::remove_var("NSH_FAKE_CLAUDE_LOG");
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
        std::env::set_var("NSH_KEEP_AWAKE_BIN", fake_keep_awake());
        std::env::set_var("NSH_FAKE_KEEP_AWAKE_LOG", &log);
    }
    let start = || {
        let mut config = app_config();
        config.viewport = Size {
            width: px(1180.0),
            height: px(780.0),
        };
        config.data_dir = Some(data_dir.to_path_buf());
        prepare_desktop_engine_config(&mut config);
        Headless::start(config).expect("start headless app")
    };
    let helper_starts = || -> Vec<(u32, String)> {
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let rest = line.strip_prefix("start pid=")?;
                let (pid, args) = rest.split_once(" args=")?;
                Some((pid.parse().ok()?, args.to_owned()))
            })
            .collect()
    };
    let wait_helper = |count: usize| -> (u32, String) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let starts = helper_starts();
            if starts.len() >= count {
                return starts[count - 1].clone();
            }
            assert!(
                std::time::Instant::now() < deadline,
                "keep-awake helper did not start: {starts:?}"
            );
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    };
    let wait_state = |needle: &str| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let state = read_state_pretty(&data_dir);
            if state.contains(needle) {
                return state;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "state missing {needle}: {state}"
            );
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    };
    let alive = |pid: u32| {
        std::process::Command::new("kill")
            .arg("-0")
            .arg(pid.to_string())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    };
    let wait_dead = |pid: u32| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while alive(pid) {
            assert!(
                std::time::Instant::now() < deadline,
                "keep-awake helper {pid} is still running"
            );
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    };
    let assert_args = |args: &str| {
        #[cfg(target_os = "macos")]
        {
            let tokens: Vec<&str> = args.split_whitespace().collect();
            assert!(tokens.contains(&"-i"), "{args}");
            assert!(tokens.contains(&"-w"), "{args}");
            let pid = std::process::id().to_string();
            assert!(
                tokens.contains(&pid.as_str()),
                "waits for daemon pid {pid}: {args}"
            );
        }
        #[cfg(target_os = "linux")]
        {
            assert!(args.contains("--what=idle"), "{args}");
            assert!(args.contains("--mode=block"), "{args}");
        }
    };

    let pid;
    {
        let mut app = start();
        app.wait_for("Open Folder").unwrap();
        app.press("id:remote-open").unwrap();
        app.wait_for("Keep computer awake").unwrap();
        assert!(
            helper_starts().is_empty(),
            "keep-awake stays off until enabled"
        );

        app.press("id:setting-prevent-sleep").unwrap();
        wait_state("\"prevent_sleep\": true");
        let (first_pid, args) = wait_helper(1);
        assert_args(&args);
        assert!(alive(first_pid), "helper {first_pid} is running");

        app.press("id:setting-prevent-sleep").unwrap();
        wait_state("\"prevent_sleep\": false");
        wait_dead(first_pid);

        app.press("id:setting-prevent-sleep").unwrap();
        wait_state("\"prevent_sleep\": true");
        let (second_pid, _) = wait_helper(2);
        assert!(alive(second_pid), "helper {second_pid} is running");
        pid = second_pid;
        drop(app);
    }
    stop_daemon(&data_dir);
    wait_dead(pid);

    {
        let mut app = start();
        app.wait_for("Open Folder").unwrap();
        let (restored_pid, args) = wait_helper(3);
        assert!(
            alive(restored_pid),
            "restored helper {restored_pid} is running"
        );
        assert_args(&args);
        app.press("id:remote-open").unwrap();
        app.wait_for("Keep computer awake").unwrap();
        app.press("id:setting-prevent-sleep").unwrap();
        wait_state("\"prevent_sleep\": false");
        wait_dead(restored_pid);
    }

    unsafe {
        std::env::remove_var("NSH_KEEP_AWAKE_BIN");
        std::env::remove_var("NSH_FAKE_KEEP_AWAKE_LOG");
    }
    let _ = std::fs::remove_dir_all(&data_dir);
    let _ = std::fs::remove_file(&log);
}

#[cfg(unix)]
#[test]
fn http_proxy_setting_validates_persists_and_reaches_agent_processes() {
    use std::os::unix::fs::PermissionsExt;
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = temp_dir("http-proxy");
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let wrapper = data_dir.join("proxy-claude");
    let wrapper_log = data_dir.join("proxy-env.log");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nprintf 'HTTP_PROXY=%s\\nHTTPS_PROXY=%s\\nALL_PROXY=%s\\nhttp_proxy=%s\\nhttps_proxy=%s\\nall_proxy=%s\\nNO_PROXY=%s\\nno_proxy=%s\\n---\\n' \"$HTTP_PROXY\" \"$HTTPS_PROXY\" \"$ALL_PROXY\" \"$http_proxy\" \"$https_proxy\" \"$all_proxy\" \"$NO_PROXY\" \"$no_proxy\" >> \"{}\"\nexec \"{}\" \"$@\"\n",
            wrapper_log.display(),
            fake_claude().display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    configure_fake_agents();
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", &wrapper);
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::remove_var("NSH_FAKE_CLAUDE_LOG");
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
    }
    let wait_state = |needle: &str| -> String {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let state = read_state_pretty(&data_dir);
            if state.contains(needle) {
                return state;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "state missing {needle}: {state}"
            );
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    };

    let mut config = app_config();
    config.viewport = Size {
        width: px(1180.0),
        height: px(780.0),
    };
    config.data_dir = Some(data_dir.to_path_buf());
    let mut app = {
        prepare_desktop_engine_config(&mut config);
        Headless::start(config)
    }
    .expect("start headless app");
    app.on_open_dialog(vec![project]).unwrap();
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    app.press("id:settings-open").unwrap();
    app.wait_for("id:settings-nav-general").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .all(|text| !text.contains("HTTP proxy") && !text.contains("HTTP 代理")),
        "proxy settings belong on the Advanced tab: {:?}",
        app.screen().texts()
    );
    app.press("id:settings-nav-advanced").unwrap();
    app.wait_for("Advanced").unwrap();
    app.wait_for("Network").unwrap();
    app.clear("id:http-proxy-input").unwrap();
    app.type_text("id:http-proxy-input", "ftp://127.0.0.1:7890")
        .unwrap();
    app.submit("id:http-proxy-input").unwrap();
    app.wait_for("Use an http, https, socks, socks4, or socks5 proxy URL.")
        .unwrap();
    app.wait_for("id:http-proxy-error").unwrap();
    let state = read_state_pretty(&data_dir);
    assert!(
        !state.contains("ftp://"),
        "invalid proxy must not be saved: {state}"
    );

    app.clear("id:http-proxy-input").unwrap();
    app.type_text("id:http-proxy-input", "http://127.0.0.1:7890")
        .unwrap();
    app.submit("id:http-proxy-input").unwrap();
    app.wait_for_gone("id:http-proxy-error", std::time::Duration::from_secs(2))
        .unwrap();
    app.clear("id:http-proxy-bypass-input").unwrap();
    app.type_text("id:http-proxy-bypass-input", "*.internal;localhost")
        .unwrap();
    app.submit("id:http-proxy-bypass-input").unwrap();
    wait_state("\"http_proxy\": \"http://127.0.0.1:7890\"");
    let state = wait_state("\"http_proxy_bypass\": \"*.internal,localhost\"");
    assert!(
        state.contains("\"http_proxy\": \"http://127.0.0.1:7890\""),
        "{state}"
    );

    app.press("id:settings-close").unwrap();
    app.wait_for_gone(
        "id:settings-nav-advanced",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    let _ = std::fs::remove_file(&wrapper_log);
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();

    let expected_env = [
        "HTTP_PROXY=http://127.0.0.1:7890",
        "HTTPS_PROXY=http://127.0.0.1:7890",
        "ALL_PROXY=http://127.0.0.1:7890",
        "http_proxy=http://127.0.0.1:7890",
        "https_proxy=http://127.0.0.1:7890",
        "all_proxy=http://127.0.0.1:7890",
        "NO_PROXY=localhost,127.0.0.1,::1,*.internal",
        "no_proxy=localhost,127.0.0.1,::1,*.internal",
    ];
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let logged = loop {
        let logged = std::fs::read_to_string(&wrapper_log).unwrap_or_default();
        if logged.contains("---") {
            break logged;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "agent process did not record proxy environment: {logged}"
        );
        std::thread::sleep(std::time::Duration::from_millis(30));
    };
    for needle in expected_env {
        assert!(logged.contains(needle), "missing `{needle}` in:\n{logged}");
    }
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn new_sessions_reuse_workspace_selection_and_toggle_restores_defaults() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("selection-memory");
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    // Picking a model in a session remembers it for the workspace.
    open_session_picker(&mut app);
    app.wait_for("id:model-option-haiku").unwrap();
    app.press("id:model-option-haiku").unwrap();
    wait_for_picker(&mut app, "Model: Haiku");
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:session-config-panel", std::time::Duration::from_secs(2))
        .unwrap();

    app.press("id:workspace-new-session-0").unwrap();
    wait_for_picker(&mut app, "Model: Haiku");

    // Turning the preference off makes new sessions use the explicit defaults again.
    app.press("id:settings-open").unwrap();
    app.press("id:settings-nav-agents").unwrap();
    app.wait_for("text:Default configuration").unwrap();
    app.wait_for("id:setting-remember-last-used").unwrap();
    app.press("id:setting-remember-last-used").unwrap();
    app.press("id:settings-close").unwrap();
    app.wait_for_gone("id:settings-nav-agents", std::time::Duration::from_secs(2))
        .unwrap();

    app.press("id:workspace-new-session-0").unwrap();
    wait_for_picker(&mut app, "Model: Sonnet");
}
