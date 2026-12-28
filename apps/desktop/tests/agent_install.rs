//! One isolated test process: every provider and npm point at fixtures before
//! the first NSH or daemon thread starts. No real install or network access.
#![cfg(unix)]

use std::fs;
use std::path::Path;
use std::time::Duration;

use nsh_app_peno::App;
use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_testing::Headless;

// The fixture writes its marker outside NSH. A UI-only wait can block until
// the deadline when the pending installer produces no additional UI commits.
fn wait_for_marker(app: &mut Headless, marker: &Path) -> Result<(), String> {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !marker.exists() {
        if std::time::Instant::now() >= deadline {
            return Err(format!("installer did not create {}", marker.display()));
        }
        app.wait(Duration::from_millis(30))?;
    }
    Ok(())
}

#[test]
fn local_agent_install_flow() -> Result<(), String> {
    let home = tempfile::tempdir().unwrap();
    let path = home.path();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    let bin = path.join(".local/bin");
    // SAFETY: this is the only test in the binary and no worker is running yet.
    unsafe {
        std::env::set_var("NSH_PENO_HOME", path);
        std::env::set_var("NSH_PENO_DAEMON_DIR", path);
        std::env::set_var("NSH_PENO_ALLOW_IN_PROCESS_DAEMON", "1");
        std::env::set_var("NSH_PENO_NO_STATE", "1");
        std::env::remove_var("NSH_DAEMON_BIN");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::set_var("NSH_GIT_BIN", fixtures.join("fake-git.py"));
        // Quota discovery runs on startup, even for undetected agents. Keep it
        // away from any credentials inherited from the developer's environment.
        for key in [
            "NSH_PENO_CLAUDE_AUTH",
            "NSH_PENO_CODEX_AUTH",
            "NSH_PENO_QODER_AUTH_DIR",
            "NSH_PENO_CODEBUDDY_AUTH",
            "NSH_PENO_COMMANDCODE_AUTH",
            "NSH_PENO_OPENCODE_AUTH",
            "NSH_PENO_DSH_CREDENTIALS",
        ] {
            std::env::set_var(key, path.join("no-credentials"));
        }
        std::env::set_var("NSH_NPM_BIN", fixtures.join("fake-npm.py"));
        std::env::set_var(
            "NSH_INSTALL_CURL_BIN",
            fixtures.join("fake-install-curl.py"),
        );
        for (key, command) in [
            ("CLAUDE", "claude"),
            ("PI", "pi"),
            ("CODEX", "codex"),
            ("QODER", "qodercli"),
            ("CODEBUDDY", "codebuddy"),
            ("ANTIGRAVITY", "agy"),
            ("COMMAND_CODE", "command-code"),
            ("OPENCODE", "opencode"),
            ("DSH", "dsh"),
            ("FX", "fx"),
        ] {
            std::env::set_var(format!("NSH_{key}_BIN"), bin.join(command));
        }
    }
    let mut config = EngineConfig::new(nsh_core::element::Root::of::<App>());
    config.viewport = Size {
        width: px(1180.0),
        height: px(780.0),
    };
    config.environment.os = nsh_core::platform::Os::MacOs;
    config.environment.idiom = nsh_core::platform::Idiom::Desktop;
    config.data_dir = Some(path.to_owned());
    let mut app = Headless::start(config).map_err(|e| e.to_string())?;
    app.wait_for("id:settings-open")?;
    app.press("id:settings-open")?;
    app.press("id:settings-nav-agents")?;
    app.wait_for("id:agents-install-hint")?;
    app.wait_for("id:default-config-select >> text:None")?;
    app.wait_for("id:agent-install-codex >> text:Install")?;
    assert!(!app.screen().matches("id:agent-toggle-codex")?);
    assert_ne!(
        app.screen().press_target("id:agent-launch-codex")?,
        app.screen().press_target("id:agent-install-codex")?
    );
    app.wait_for("id:agent-install-antigravity >> text:Install")?;
    app.wait_for("id:agent-install-fx >> text:Install")?;
    app.press("id:agent-launch-antigravity")?;
    app.wait_for("antigravity.google → ~/.local/bin/agy")?;
    app.press("id:agent-guide-antigravity")?;
    app.wait_until("official install guide", Duration::from_secs(2), |s| {
        s.opened_urls()
            .iter()
            .any(|url| url == "https://antigravity.google/download/#antigravity-cli")
    })?;
    app.press("id:agent-launch-antigravity")?;
    app.press("id:agent-launch-pi")?;
    app.wait_for("id:agent-launch-command-pi")?;
    app.type_text(
        "id:agent-launch-command-pi",
        fixtures.join("fake-pi.py").to_str().unwrap(),
    )?;
    app.wait_for("id:agent-header-pi >> text:Custom")?;
    assert!(!app.screen().matches("id:agent-install-pi")?);
    app.press("id:agent-launch-command-reset-pi")?;
    app.wait_for("id:agent-install-pi")?;
    app.press("id:agent-launch-pi")?;
    assert!(!path.join("attempts").exists());

    fs::write(path.join("hold"), "").unwrap();
    app.press("id:agent-install-codex")?;
    app.wait_for("id:agent-header-codex >> text:Installing…")?;
    wait_for_marker(&mut app, &path.join("started"))?;
    assert!(!app.screen().matches("id:agent-launch-command-codex")?);
    app.press("id:settings-close")?;
    app.wait_for_gone("id:settings-nav-agents", Duration::from_secs(2))?;
    app.press("id:settings-open")?;
    app.press("id:settings-nav-agents")?;
    app.wait_for("id:agent-install-codex >> text:Cancel")?;
    app.press("id:agent-install-codex")?;
    app.wait_for("id:agent-install-codex >> text:Install")?;
    assert!(!bin.join("codex").exists());
    assert_eq!(
        fs::read_dir(path.join(".local/share/peno/agents"))
            .unwrap()
            .count(),
        0
    );
    fs::remove_file(path.join("hold")).unwrap();

    fs::write(path.join("network-error"), "").unwrap();
    app.press("id:agent-install-codex")?;
    app.wait_for("id:agent-install-error-codex")?;
    app.wait_for("id:agent-install-codex >> text:Retry")?;
    assert!(
        !app.screen()
            .texts()
            .iter()
            .any(|t| t.contains("secret diagnostic"))
    );
    fs::remove_file(path.join("network-error")).unwrap();
    app.press("id:agent-install-codex")?;
    app.wait_for("id:agent-header-codex >> text:Detected")?;
    app.wait_for("id:agent-toggle-codex")?;
    app.wait_for("id:default-config-select >> text:Codex · Default model · Default")?;
    app.wait_for("codex-cli 0.174.0")?;
    app.wait_for("id:agent-login-codex")?;
    app.press("Copy command")?;
    app.wait_for("Copied")?;
    assert_eq!(app.screen().clipboard(), Some("~/.local/bin/codex login"));
    app.press("id:agent-login-dismiss-codex")?;
    app.wait_for_gone("id:agent-login-codex", Duration::from_secs(2))?;
    assert!(bin.join("codex").is_symlink());

    // An npm success exit without the expected bin must not enable a provider.
    fs::write(path.join("no-bin"), "").unwrap();
    app.press("id:agent-install-pi")?;
    app.wait_for("id:agent-install-error-pi")?;
    assert!(!bin.join("pi").exists());
    fs::remove_file(path.join("no-bin")).unwrap();
    app.press("id:agent-install-pi")?;
    app.wait_for("id:agent-header-pi >> text:Detected")?;
    app.wait_for("id:default-config-select >> text:Codex · Default model · Default")?;
    app.press("id:agent-toggle-pi")?;
    app.wait_for("id:agent-header-pi >> text:Disabled")?;
    app.press("id:agents-refresh")?;
    app.wait_for("id:agent-header-pi >> text:Disabled")?;
    app.press("id:agent-login-dismiss-pi")?;
    // No npm for native releases, no shell profile edits, no executable until verified.
    fs::write(path.join("hold-native"), "").unwrap();
    app.press("id:agent-install-antigravity")?;
    wait_for_marker(&mut app, &path.join("native-started"))?;
    app.press("id:agent-install-antigravity")?;
    app.wait_for("id:agent-install-antigravity >> text:Install")?;
    assert!(!bin.join("agy").exists());
    fs::remove_file(path.join("hold-native")).unwrap();
    for (key, command) in [("antigravity", "agy"), ("fx", "fx")] {
        let install = format!("id:agent-install-{key}");
        fs::write(path.join("corrupt"), "").unwrap();
        app.press(&install)?;
        app.wait_for(&format!("id:agent-install-error-{key}"))?;
        app.wait_for("The download could not be verified. Nothing was installed. Retry or use the official guide.")?;
        assert!(!bin.join(command).exists());
        fs::remove_file(path.join("corrupt")).unwrap();
        app.press(&install)?;
        app.wait_for(&format!("id:agent-header-{key} >> text:Detected"))?;
        app.wait_for(&format!("id:agent-login-{key}"))?;
        app.press("Copy command")?;
        app.wait_for("Copied")?;
        assert_eq!(
            app.screen().clipboard(),
            Some(format!("~/.local/bin/{command} login").as_str())
        );
        app.press(&format!("id:agent-login-dismiss-{key}"))?;
        assert!(bin.join(command).is_file());
        app.wait_for("id:default-config-select >> text:Codex · Default model · Default")?;
    }
    assert!(!path.join(".zshrc").exists());
    assert!(!path.join(".bashrc").exists());
    fs::write(bin.join("claude"), "do not overwrite").unwrap();
    app.press("id:agent-install-claude")?;
    app.wait_for("id:agent-install-error-claude")?;
    assert_eq!(
        fs::read_to_string(bin.join("claude")).unwrap(),
        "do not overwrite"
    );
    assert_eq!(
        fs::read_to_string(path.join("attempts")).unwrap(),
        "codex\ncodex\ncodex\npi\npi\n"
    );
    Ok(())
}
