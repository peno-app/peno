//! V2 primary window geometry, destination rail and retained draft.
use super::support::*;
use nsh_core::prelude::*;
use nsh_testing::Headless;

fn bounds(app: &Headless, id: &str) -> Bounds<Points> {
    app.screen()
        .layout(id)
        .unwrap()
        .unwrap_or_else(|| panic!("missing {id}"))
        .bounds
}

#[test]
fn v2_rail_survives_directory_and_drafts_follow_the_existing_sessions() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _, _) = start_app_with_os("v2-layout", Some(nsh_core::platform::Os::MacOs));
    app.wait_for("id:workspace-welcome").unwrap();
    app.wait_for("id:navigation-rail").unwrap();
    app.set_viewport(Size::new(px(1280.0), px(840.0))).unwrap();
    let rail = bounds(&app, "id:navigation-rail");
    let directory = bounds(&app, "id:sidebar");
    let canvas = bounds(&app, "id:main-pane");
    assert_eq!(rail.size.width, px(76.0));
    assert_eq!(directory.size.width, px(244.0));
    assert_eq!(directory.origin.x, rail.size.width);
    assert_eq!(canvas.origin.x, directory.origin.x + directory.size.width);
    assert_eq!(canvas.size.width, px(960.0));
    assert!(
        app.screen()
            .accessibility(Some("id:sessions-open"))
            .unwrap()
            .unwrap()
            .selected
    );

    app.wait_for("id:rail-logo").unwrap();
    assert!(app.screen().press_target("id:rail-logo").unwrap().is_none());
    app.press("id:welcome-open-folder").unwrap();
    app.wait_for("id:new-session-intro").unwrap();
    app.type_text("id:composer-input", "keep this V2 draft")
        .unwrap();
    app.type_text("id:sidebar-search", "V2").unwrap();
    app.press("id:sidebar-hide").unwrap();
    assert!(app.screen().layout("id:sidebar").unwrap().is_none());
    assert_eq!(bounds(&app, "id:navigation-rail").size.width, px(76.0));
    assert_eq!(bounds(&app, "id:main-pane").origin.x, px(76.0));

    app.press("id:usage-open").unwrap();
    app.wait_for("id:usage-window").unwrap();
    assert!(
        app.screen()
            .accessibility(Some("id:usage-open"))
            .unwrap()
            .unwrap()
            .selected
    );
    assert!(!app.screen().selected("id:sessions-open").unwrap());
    app.press("id:sessions-open").unwrap();
    app.wait_for("id:sidebar").unwrap();
    assert_eq!(bounds(&app, "id:main-pane").origin.x, canvas.origin.x);
    app.wait_for("keep this V2 draft").unwrap();
    assert_eq!(
        app.screen().input_field_text("id:sidebar-search").unwrap(),
        Some("V2")
    );

    app.press("id:sidebar-hide").unwrap();
    app.press_key("cmd+k").unwrap();
    assert_eq!(
        app.screen().input_field_text("id:sidebar-search").unwrap(),
        Some("V2")
    );
    app.press_key("escape").unwrap();
    assert_eq!(
        app.screen().input_field_text("id:sidebar-search").unwrap(),
        Some("")
    );

    app.press("id:remote-open").unwrap();
    app.wait_for("id:main-pane >> id:remote-page").unwrap();
    assert!(app.screen().selected("id:remote-open").unwrap());
    assert!(!app.screen().selected("id:sessions-open").unwrap());
    assert!(app.screen().layout("id:sidebar").unwrap().is_none());
    assert_eq!(bounds(&app, "id:main-pane").origin.x, rail.size.width);
    assert!(!app.screen().matches("id:settings-nav").unwrap());
    app.press("id:settings-open").unwrap();
    app.wait_for("id:settings-nav-general").unwrap();
    assert!(!app.screen().matches("id:settings-nav-mobile").unwrap());
    app.press("id:settings-close").unwrap();
    app.wait_for("id:remote-page").unwrap();
    app.press("id:sessions-open").unwrap();
    app.wait_for("id:composer-input").unwrap();
    assert!(!app.screen().matches("id:remote-page").unwrap());
    assert_eq!(
        app.screen().input_field_text("id:composer-input").unwrap(),
        Some("keep this V2 draft")
    );
    app.press("id:remote-open").unwrap();
    app.press_key("cmd+k").unwrap();
    app.wait_for("id:sidebar-search").unwrap();
    assert!(app.screen().selected("id:sessions-open").unwrap());
}

#[test]
fn rail_switches_the_directory_with_the_main_pane() -> Result<(), String> {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _, _) = start_app_direct("rail-directories", Some(nsh_core::platform::Os::MacOs));
    app.wait_for("id:workspace-welcome")?;
    app.press("id:welcome-open-folder")?;
    app.wait_for(input_selector())?;
    app.type_text(input_selector(), "Project draft")?;
    app.type_text("id:sidebar-search", "Project")?;
    app.press("id:sidebar-hide")?;

    app.press("id:automations-open")?;
    app.wait_for("id:automations-window")?;
    app.wait_for("id:sidebar >> text:Automations")?;
    app.wait_for("id:sidebar >> text:No automations yet")?;
    assert!(!app.screen().matches("id:workspaces-section")?);
    assert!(!app.screen().matches("id:sidebar-new-session")?);
    assert!(!app.screen().matches("id:sidebar-open-folder")?);
    assert_eq!(
        app.screen().input_field_text("id:sidebar-search")?,
        Some("")
    );
    app.type_text("id:sidebar-search", "Nightly")?;
    app.wait_for("id:sidebar-search-empty")?;

    app.press("id:bots-open")?;
    app.wait_for("id:bots-section")?;
    app.type_text("id:sidebar-search", "Scout")?;
    app.press("id:usage-open")?;
    app.wait_for("id:usage-window")?;
    app.wait_for("id:sidebar >> text:Usage")?;
    assert!(!app.screen().matches("id:bots-section")?);
    assert!(!app.screen().matches("id:bot-new")?);
    assert_eq!(
        app.screen().input_field_text("id:sidebar-search")?,
        Some("")
    );
    app.type_text("id:sidebar-search", "Codex")?;
    app.press("id:sidebar-hide")?;
    app.press_key("cmd+k")?;
    app.wait_for("id:sidebar >> text:Usage")?;
    app.press_key("escape")?;
    assert_eq!(
        app.screen().input_field_text("id:sidebar-search")?,
        Some("")
    );

    app.press("id:automations-open")?;
    app.wait_for("id:sidebar >> text:Automations")?;
    assert_eq!(
        app.screen().input_field_text("id:sidebar-search")?,
        Some("Nightly")
    );
    app.press("id:sidebar-search-empty-clear")?;
    app.wait_for("id:sidebar >> text:No automations yet")?;
    app.press("id:sessions-open")?;
    app.wait_for("id:workspaces-section")?;
    assert_eq!(
        app.screen().input_field_text("id:sidebar-search")?,
        Some("Project")
    );
    assert_eq!(
        app.screen().input_field_text(input_selector())?,
        Some("Project draft")
    );
    Ok(())
}

#[test]
fn session_search_and_rename_work_independently_of_the_directory() -> Result<(), String> {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _, _) = start_app_direct("v2-search", Some(nsh_core::platform::Os::MacOs));
    app.wait_for("id:welcome-open-folder")?;
    app.press("id:welcome-open-folder")?;
    app.wait_for(input_selector())?;
    app.type_text(input_selector(), "check the cache")?;
    app.wait_for("id:session-more-1")?;
    app.press("id:workspace-toggle-0")?;
    app.wait_for_gone("id:session-more-1", std::time::Duration::from_secs(2))?;
    app.type_text("id:sidebar-search", "cache")?;
    app.wait_for("1 result")?;
    app.wait_for("id:session-more-1")?;
    app.press("id:sidebar-search-clear")?;
    app.wait_for_gone("id:session-more-1", std::time::Duration::from_secs(2))?;
    app.press("id:sidebar-hide")?;
    app.press("id:header-session-more")?;
    app.press("id:header-session-rename")?;
    app.wait_for("role:dialog[Rename session]")?;
    app.clear("id:session-rename-input-1")?;
    assert!(!app.screen().enabled("id:session-rename-save-1")?);
    app.type_text("id:session-rename-input-1", "Cache work")?;
    app.submit("id:session-rename-input-1")?;
    app.wait_for("Cache work")?;
    assert!(!app.shows("id:sidebar"));
    assert_eq!(
        app.screen().input_field_text(input_selector())?,
        Some("check the cache")
    );
    Ok(())
}

#[test]
fn v2_canvas_and_settings_fit_at_minimum_window_size() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _, _) = start_app_direct("v2-min-window", Some(nsh_core::platform::Os::MacOs));
    app.wait_for("id:workspace-welcome").unwrap();
    app.set_viewport(Size::new(px(880.0), px(560.0))).unwrap();
    app.wait_for("id:navigation-rail").unwrap();
    let rail = bounds(&app, "id:navigation-rail");
    let directory = bounds(&app, "id:sidebar");
    let canvas = bounds(&app, "id:main-pane");
    assert_eq!(rail.size.width, px(76.0));
    assert_eq!(directory.size.width, px(224.0));
    assert_eq!(canvas.size.width, px(580.0));
    let schedule = bounds(&app, "id:automations-open");
    let bots = bounds(&app, "id:bots-open");
    let usage = bounds(&app, "id:usage-open");
    assert!(schedule.bottom() <= bots.origin.y && bots.bottom() <= usage.origin.y);
    assert!(bounds(&app, "id:settings-open").bottom() <= rail.bottom());
    app.press("id:settings-open").unwrap();
    app.wait_for("id:settings-form").unwrap();
    app.set_viewport(Size::new(px(780.0), px(560.0))).unwrap();
    app.wait_for("id:settings-nav-general").unwrap();
    let about = bounds(&app, "id:settings-nav-about");
    let brand = bounds(&app, "id:settings-brand");
    assert!(
        about.bottom() <= brand.origin.y,
        "{about:?} overlaps {brand:?}"
    );
    for id in [
        "id:settings-nav-general",
        "id:settings-nav-about",
        "id:settings-brand",
        "id:settings-scroll",
        "id:settings-close",
    ] {
        let rect = bounds(&app, id);
        assert!(
            rect.size.width.0 > 0.0 && rect.size.height.0 > 0.0,
            "{id}: {rect:?}"
        );
        assert!(
            rect.origin.x.0 >= -1.0 && rect.origin.x.0 + rect.size.width.0 <= 781.0,
            "{id} overflows window: {rect:?}"
        );
        assert!(
            rect.origin.y.0 >= -1.0 && rect.origin.y.0 + rect.size.height.0 <= 561.0,
            "{id} overflows window: {rect:?}"
        );
    }
    // General now includes the follow-up picker. Content may scroll vertically,
    // but must stay within the form column and its last control must be reachable.
    let form = bounds(&app, "id:settings-form");
    let viewport = bounds(&app, "id:settings-scroll");
    assert!(form.origin.x >= viewport.origin.x && form.right() <= viewport.right());
    if form.bottom() > viewport.bottom() {
        app.scroll("id:settings-scroll", form.size.height).unwrap();
    }
    let steer = bounds(&app, "id:follow-up-steer");
    assert!(steer.origin.y >= viewport.origin.y && steer.bottom() <= viewport.bottom());
}
