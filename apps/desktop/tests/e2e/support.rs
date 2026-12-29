//! Shared headless app setup for the end-to-end tests.

use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_testing::{Headless as RawHeadless, Screen};

use nsh_app_peno::App;

/// Desktop e2e tests run on shared CI runners where spawning the fake CLI,
/// daemon discovery and the first UI frame can together exceed the raw
/// five-second default. Give headless waits a wider budget than the library
/// default while keeping all other `Headless` behavior unchanged.
const E2E_WAIT: Duration = Duration::from_secs(15);

pub(super) struct Headless(RawHeadless);

impl Headless {
    pub fn start(config: EngineConfig) -> std::io::Result<Self> {
        RawHeadless::start(config).map(Self)
    }

    pub fn press(&mut self, selector: &str) -> Result<(), String> {
        self.0.press(selector)?;
        if selector == "Open Folder" {
            // The workspace opens in stages: the session appears before its
            // async seeding settles. Let it finish so the first composer/picker
            // interaction is not dropped by a later session swap.
            self.0.wait(Duration::from_millis(500))?;
        }
        Ok(())
    }

    pub fn wait_for(&mut self, selector: &str) -> Result<(), String> {
        self.0.wait_for_within(selector, E2E_WAIT)
    }

    pub(super) fn wait_for_short(
        &mut self,
        selector: &str,
        timeout: Duration,
    ) -> Result<(), String> {
        self.0.wait_for_within(selector, timeout)
    }

    pub fn wait_for_within(&mut self, selector: &str, timeout: Duration) -> Result<(), String> {
        self.0.wait_for_within(selector, timeout.max(E2E_WAIT))
    }

    pub fn wait_for_gone(&mut self, selector: &str, timeout: Duration) -> Result<(), String> {
        self.0.wait_for_gone(selector, timeout.max(E2E_WAIT))
    }

    pub fn wait_until(
        &mut self,
        what: &str,
        timeout: Duration,
        done: impl Fn(&Screen) -> bool,
    ) -> Result<(), String> {
        self.0.wait_until(what, timeout.max(E2E_WAIT), done)
    }
}

impl Deref for Headless {
    type Target = RawHeadless;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for Headless {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

pub(super) static ENV_LOCK: Mutex<()> = Mutex::new(());

pub(super) fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

/// Reads `state.json` and normalizes it to pretty JSON so string-based
/// assertions keep matching `"key": value` regardless of compact serialization.
pub(super) fn read_state_pretty(data_dir: &Path) -> String {
    let raw = std::fs::read_to_string(data_dir.join("state.json")).unwrap_or_default();
    match serde_json::from_str::<serde_json::Value>(&raw) {
        Ok(value) => serde_json::to_string_pretty(&value).unwrap_or(raw),
        Err(_) => raw,
    }
}

/// Polls until persisted `state.json` satisfies a predicate, returning pretty JSON.
pub(super) fn wait_for_state_where(
    data_dir: &Path,
    description: &str,
    ready: impl Fn(&str) -> bool,
) -> String {
    let deadline = std::time::Instant::now() + E2E_WAIT;
    loop {
        let state = read_state_pretty(data_dir);
        if ready(&state) {
            return state;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "state never matched {description}: {state}"
        );
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
}

/// Polls until persisted `state.json` contains `needle`, returning pretty JSON.
pub(super) fn wait_for_state_text(data_dir: &Path, needle: &str) -> String {
    wait_for_state_where(data_dir, &format!("contains {needle}"), |state| {
        state.contains(needle)
    })
}

/// Polls until persisted `state.json` no longer contains `needle`, returning pretty JSON.
pub(super) fn wait_for_state_without(data_dir: &Path, needle: &str) -> String {
    wait_for_state_where(data_dir, &format!("excludes {needle}"), |state| {
        !state.contains(needle)
    })
}

pub(super) fn fake_claude() -> PathBuf {
    fixture("fake-claude.py")
}

pub(super) fn fake_pi() -> PathBuf {
    fixture("fake-pi.py")
}

pub(super) fn fake_codex() -> PathBuf {
    fixture("fake-codex.py")
}

pub(super) fn fake_qoder() -> PathBuf {
    fixture("fake-qoder.py")
}

pub(super) fn fake_codebuddy() -> PathBuf {
    fixture("fake-codebuddy.py")
}

pub(super) fn fake_antigravity() -> PathBuf {
    fixture("fake-antigravity.py")
}

pub(super) fn fake_command_code() -> PathBuf {
    fixture("fake-command-code.py")
}

pub(super) fn fake_opencode() -> PathBuf {
    fixture("fake-opencode.py")
}

pub(super) fn fake_dsh() -> PathBuf {
    fixture("fake-dsh.py")
}

pub(super) fn fake_fx() -> PathBuf {
    fixture("fake-fx.py")
}

pub(super) fn fake_git() -> PathBuf {
    fixture("fake-git.py")
}

pub(super) fn fake_keep_awake() -> PathBuf {
    fixture("fake-keep-awake.py")
}

static LAST_HELPER_DAEMON_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Test-only desktop daemon isolation: give each headless app its own state dir
/// and opt into the embedded test daemon when no `peno-daemon` binary is beside
/// the test runner. Explicit `NSH_PENO_DAEMON_DIR` setups (shared external
/// daemons) are left untouched.
pub(super) fn prepare_desktop_engine_config(config: &mut EngineConfig) {
    let mut last = LAST_HELPER_DAEMON_DIR
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let current = std::env::var_os("NSH_PENO_DAEMON_DIR").map(PathBuf::from);
    if (current.is_none() || current.as_ref() == last.as_ref())
        && let Some(dir) = config.data_dir.clone()
    {
        // SAFETY: e2e callers hold ENV_LOCK while starting apps serially.
        unsafe { std::env::set_var("NSH_PENO_DAEMON_DIR", &dir) };
        *last = Some(dir);
    }
    // SAFETY: same test-serialized setup path.
    unsafe { std::env::set_var("NSH_PENO_ALLOW_IN_PROCESS_DAEMON", "1") };
}

pub(super) fn start_app(tag: &str) -> (Headless, PathBuf, PathBuf) {
    start_app_with_os(tag, None)
}

pub(super) fn start_app_with_os(
    tag: &str,
    os: Option<nsh_core::platform::Os>,
) -> (Headless, PathBuf, PathBuf) {
    start_app_with_root(tag, os, nsh_testing::windowed_root::<App>())
}

/// Mounts `App` directly as `main.rs` does, without `windowed_root`'s extra
/// wrapper window, so the app's own window lifecycle is the one under test.
pub(super) fn start_app_direct(
    tag: &str,
    os: Option<nsh_core::platform::Os>,
) -> (Headless, PathBuf, PathBuf) {
    start_app_with_root(tag, os, nsh_core::element::Root::of::<App>())
}

// Call before spawning the daemon: it discovers agents before the UI attaches.
pub(super) fn configure_fake_agents() {
    // SAFETY: callers hold ENV_LOCK for the duration of the test.
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fake_claude());
        std::env::set_var("NSH_PI_BIN", fake_pi());
        std::env::set_var("NSH_CODEX_BIN", fake_codex());
        std::env::set_var("NSH_QODER_BIN", fake_qoder());
        std::env::set_var("NSH_CODEBUDDY_BIN", fake_codebuddy());
        std::env::set_var("NSH_ANTIGRAVITY_BIN", fake_antigravity());
        std::env::set_var("NSH_COMMAND_CODE_BIN", fake_command_code());
        std::env::set_var("NSH_OPENCODE_BIN", fake_opencode());
        std::env::set_var("NSH_DSH_BIN", fake_dsh());
        std::env::set_var("NSH_FX_BIN", fake_fx());
    }
}

fn start_app_with_root(
    tag: &str,
    os: Option<nsh_core::platform::Os>,
    root: nsh_core::element::Root,
) -> (Headless, PathBuf, PathBuf) {
    let log = std::env::temp_dir().join(format!("nsh-peno-{tag}-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log);
    let home = std::env::temp_dir().join(format!("nsh-peno-home-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    configure_fake_agents();
    // SAFETY: tests run serially (ENV_LOCK); no other thread in this process reads the environment.
    unsafe {
        std::env::set_var("NSH_GIT_BIN", fake_git());
        std::env::set_var("NSH_PENO_NO_STATE", "1");
        std::env::set_var("NSH_PENO_HOME", &home);
        std::env::set_var("NSH_FAKE_CLAUDE_LOG", &log);
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_PI_MODELS");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
        std::env::remove_var("NSH_FAKE_ACP_LOG");
        std::env::remove_var("NSH_FAKE_ACP_FORCE_PERMISSION");
        std::env::remove_var("NSH_FAKE_ACP_REJECT_MODE");
        std::env::remove_var("NSH_FAKE_ACP_BUSY_MODE");
        std::env::remove_var("NSH_FAKE_ACP_AUTH_REQUIRED");
        std::env::remove_var("NSH_FAKE_TITLE_FAIL");
        std::env::remove_var("NSH_FAKE_CLAUDE_FIRST_DELAY");
        std::env::remove_var("NSH_FAKE_CLAUDE_SLOW");
        std::env::remove_var("NSH_FAKE_CLAUDE_TOOL_RESULT_DELAY");
        std::env::remove_var("NSH_FAKE_CLAUDE_STEP_GAP");
        std::env::remove_var("NSH_FAKE_CLAUDE_OUTPUT_TOKENS");
        std::env::remove_var("NSH_CLAUDE_BIN_UNUSED");
        std::env::remove_var("FX_PERMISSION_MODE");
        std::env::remove_var("FX_MODEL");
        std::env::remove_var("FX_EFFORT");
        std::env::remove_var("FX_HOME");
    }
    let project = std::env::temp_dir().join(format!("nsh-peno-proj-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut config = EngineConfig::new(root);
    config.viewport = Size {
        width: px(1180.0),
        height: px(780.0),
    };
    config.data_dir = Some(home.clone());
    if let Some(os) = os {
        config.environment.os = os;
    }
    let mut app = {
        prepare_desktop_engine_config(&mut config);
        RawHeadless::start(config).map(Headless)
    }
    .expect("start headless app");
    app.on_open_dialog(vec![project.clone()]).unwrap();
    (app, project, log)
}

pub(super) fn input_selector() -> &'static str {
    "id:composer-input"
}

pub(super) fn choose_option(app: &mut Headless, option: &str) {
    app.press(option).unwrap();
    app.wait_for_gone(option, std::time::Duration::from_secs(2))
        .unwrap();
}

pub(super) fn open_session_picker(app: &mut Headless) {
    for _ in 0..5 {
        app.press("id:session-config-picker").unwrap();
        if app
            .wait_for_short("id:session-config-panel", Duration::from_millis(500))
            .is_ok()
        {
            return;
        }
    }
    panic!("session config picker never opened");
}

/// Browse another agent, then commit its configured default without overriding it.
pub(super) fn choose_agent_default(app: &mut Headless, agent: &str) {
    let option = format!("id:agent-option-{agent}");
    app.wait_for(&option).unwrap();
    app.press(&option).unwrap();
    choose_option(app, "id:session-config-use-default");
}

/// Hover a model row and wait for its thinking-level flyout to open.
pub(super) fn open_model_effort_menu(app: &mut Headless, model_key: &str) {
    app.hover(&format!("id:model-option-{model_key}")).unwrap();
    app.wait_for(&format!("id:model-effort-menu-{model_key}"))
        .unwrap();
}

/// Hover a model row, then choose one of its thinking levels.
pub(super) fn choose_model_effort(app: &mut Headless, model_key: &str, effort_id: &str) {
    open_model_effort_menu(app, model_key);
    let option = format!("id:effort-option-{effort_id}");
    app.wait_for(&option).unwrap();
    app.press(&option).unwrap();
}

/// Open a model row's thinking-level flyout through its trailing affordance,
/// for touch and keyboard paths where hover is unavailable.
pub(super) fn open_model_effort_menu_by_click(app: &mut Headless, model_key: &str) {
    app.press(&format!("id:model-effort-trigger-{model_key}"))
        .unwrap();
    app.wait_for(&format!("id:model-effort-menu-{model_key}"))
        .unwrap();
}

/// Open a model row's thinking-level flyout by click, then choose a level.
pub(super) fn choose_model_effort_by_click(app: &mut Headless, model_key: &str, effort_id: &str) {
    open_model_effort_menu_by_click(app, model_key);
    let option = format!("id:effort-option-{effort_id}");
    app.wait_for(&option).unwrap();
    app.press(&option).unwrap();
}

pub(super) fn wait_for_picker(app: &mut Headless, needle: &str) {
    let needle = needle.to_owned();
    app.wait_until(
        &format!("session config picker containing `{needle}`"),
        std::time::Duration::from_secs(5),
        move |screen| {
            screen
                .accessibility(Some("id:session-config-picker"))
                .ok()
                .flatten()
                .is_some_and(|node| node.name.contains(&needle))
        },
    )
    .unwrap();
}

pub(super) fn assert_agent_locked(app: &mut Headless) {
    open_session_picker(app);
    app.wait_for("id:session-config-panel").unwrap();
    app.wait_for_gone("id:agent-section", std::time::Duration::from_secs(2))
        .unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:session-config-panel", std::time::Duration::from_secs(2))
        .unwrap();
}
