//! Shared headless app setup for the end-to-end tests.

pub(super) use crate::tsx_app::app_config;

use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_testing::{Headless as RawHeadless, Screen};

use tempfile::TempDir;

/// Desktop e2e tests run on shared CI runners where spawning the fake CLI,
/// daemon discovery and the first UI frame can together exceed the raw
/// five-second default. Give headless waits a wider budget than the library
/// default while keeping all other `Headless` behavior unchanged.
const E2E_WAIT: Duration = Duration::from_secs(15);

pub(super) struct Headless {
    inner: RawHeadless,
    /// Temp dirs owned by the app for the duration of the test; dropped after
    /// the app tears down its agents.
    temp_dirs: Vec<TestTemp>,
}

impl Headless {
    pub fn start(config: EngineConfig) -> std::io::Result<Self> {
        RawHeadless::start(config).map(|inner| Self {
            inner,
            temp_dirs: Vec::new(),
        })
    }

    pub(super) fn keep_temp(&mut self, dir: TestTemp) {
        self.temp_dirs.push(dir);
    }

    pub fn press(&mut self, selector: &str) -> Result<(), String> {
        self.inner.press(selector)?;
        if selector == "Open Folder" {
            // The workspace opens in stages: the session appears before its
            // async seeding settles. Let it finish so the first composer/picker
            // interaction is not dropped by a later session swap.
            self.inner.wait(Duration::from_millis(500))?;
        }
        Ok(())
    }

    pub fn wait_for(&mut self, selector: &str) -> Result<(), String> {
        self.inner.wait_for_within(selector, E2E_WAIT)
    }

    pub(super) fn wait_for_short(
        &mut self,
        selector: &str,
        timeout: Duration,
    ) -> Result<(), String> {
        self.inner.wait_for_within(selector, timeout)
    }

    pub fn wait_for_within(&mut self, selector: &str, timeout: Duration) -> Result<(), String> {
        self.inner.wait_for_within(selector, timeout.max(E2E_WAIT))
    }

    pub fn wait_for_gone(&mut self, selector: &str, timeout: Duration) -> Result<(), String> {
        self.inner.wait_for_gone(selector, timeout.max(E2E_WAIT))
    }

    pub fn wait_until(
        &mut self,
        what: &str,
        timeout: Duration,
        done: impl Fn(&Screen) -> bool,
    ) -> Result<(), String> {
        self.inner.wait_until(what, timeout.max(E2E_WAIT), done)
    }
}

impl Deref for Headless {
    type Target = RawHeadless;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl DerefMut for Headless {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

// Temp paths are also tracked until process exit: a background engine or child
// process can briefly recreate files after a test's guard drops. The exit hook
// removes whatever is left once the test binary stops its threads.
static TRACKED_TEMP_PATHS: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

fn sweep_stale_temp_paths() {
    static ONCE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    ONCE.get_or_init(|| {
        let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
            return;
        };
        let now = std::time::SystemTime::now();
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if !name.starts_with("nsh-peno-") {
                continue;
            }
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            let Ok(modified) = metadata.modified() else {
                continue;
            };
            let stale = now
                .duration_since(modified)
                .is_ok_and(|age| age >= std::time::Duration::from_secs(6 * 3600));
            if stale {
                if metadata.is_dir() {
                    let _ = std::fs::remove_dir_all(entry.path());
                } else {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    });
}

fn track_temp_path(path: &Path) {
    sweep_stale_temp_paths();
    static REGISTERED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    REGISTERED.get_or_init(|| {
        // SAFETY: `atexit` is provided by the platform C runtime linked into
        // every Rust binary; the callback only touches process-local state.
        unsafe {
            atexit(cleanup_temp_paths_at_exit);
        }
    });
    TRACKED_TEMP_PATHS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(path.to_path_buf());
}

extern "C" fn cleanup_temp_paths_at_exit() {
    let paths = std::mem::take(&mut *TRACKED_TEMP_PATHS.lock().unwrap_or_else(|e| e.into_inner()));
    for path in paths {
        if path.is_dir() {
            let _ = std::fs::remove_dir_all(path);
        } else {
            let _ = std::fs::remove_file(path);
        }
    }
}

unsafe extern "C" {
    fn atexit(callback: extern "C" fn()) -> i32;
}

/// Test temp directory that removes itself once every clone is dropped.
#[derive(Clone, Debug)]
pub(super) struct TestTemp {
    inner: Arc<TempDir>,
}

impl TestTemp {
    pub fn new(tag: &str) -> Self {
        let dir = tempfile::Builder::new()
            .prefix(&format!("nsh-peno-{tag}-"))
            .tempdir()
            .expect("create test temp dir");
        track_temp_path(dir.path());
        Self {
            inner: Arc::new(dir),
        }
    }

    pub fn path(&self) -> &Path {
        self.inner.path()
    }
}

impl Deref for TestTemp {
    type Target = Path;

    fn deref(&self) -> &Path {
        self.inner.path()
    }
}

impl AsRef<Path> for TestTemp {
    fn as_ref(&self) -> &Path {
        self.inner.path()
    }
}

impl AsRef<std::ffi::OsStr> for TestTemp {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.inner.path().as_os_str()
    }
}

/// Test log file removed once every clone is dropped.
#[derive(Clone, Debug)]
pub(super) struct TestLog {
    path: PathBuf,
    _guard: Arc<tempfile::TempPath>,
}

impl TestLog {
    pub fn new(tag: &str) -> Self {
        let file = tempfile::Builder::new()
            .prefix(&format!("nsh-peno-{tag}-"))
            .suffix(".log")
            .tempfile()
            .expect("create test log");
        let path = file.path().to_path_buf();
        track_temp_path(&path);
        Self {
            path,
            _guard: Arc::new(file.into_temp_path()),
        }
    }

    #[allow(dead_code)]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Deref for TestLog {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for TestLog {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<std::ffi::OsStr> for TestLog {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.path.as_os_str()
    }
}

pub(super) fn temp_dir(tag: &str) -> TestTemp {
    TestTemp::new(tag)
}

pub(super) fn temp_log(tag: &str) -> TestLog {
    TestLog::new(tag)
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
static LAST_APP_HOME: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Home directory of the most recently started app (`start_app*`).
pub(super) fn last_app_home() -> PathBuf {
    LAST_APP_HOME
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .expect("start_app was called")
}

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
    start_app_with_config(tag, os, app_config())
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

pub(super) fn start_app_with_config(
    tag: &str,
    os: Option<nsh_core::platform::Os>,
    mut config: EngineConfig,
) -> (Headless, PathBuf, PathBuf) {
    let tag = tag.replace(|c: char| !c.is_ascii_alphanumeric() && c != '-', "-");
    let temp_root = temp_dir(&format!("{tag}-root"));
    let log = temp_root.path().join(format!("{tag}.log"));
    let home = temp_root.path().join("home");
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
    let project = temp_root.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    *LAST_APP_HOME.lock().unwrap_or_else(|e| e.into_inner()) = Some(home.clone());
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
        Headless::start(config)
    }
    .expect("start headless app");
    app.keep_temp(temp_root);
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
    if app
        .wait_for_short("id:session-config-use-default", Duration::from_millis(300))
        .is_ok()
    {
        choose_option(app, "id:session-config-use-default");
    } else {
        // The session already uses this agent's default (remembered selection).
        app.press_key("escape").unwrap();
        app.wait_for_gone("id:session-config-panel", Duration::from_secs(2))
            .unwrap();
    }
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
    let trigger = format!("id:model-effort-trigger-{model_key}");
    let menu = format!("id:model-effort-menu-{model_key}");
    for _ in 0..5 {
        app.press(&trigger).unwrap();
        if app
            .wait_for_short(&menu, Duration::from_millis(500))
            .is_ok()
        {
            return;
        }
    }
    panic!("model effort menu `{model_key}` never opened");
}

/// Open a model row's thinking-level flyout by click, then choose a level.
pub(super) fn choose_model_effort_by_click(app: &mut Headless, model_key: &str, effort_id: &str) {
    let menu = format!("id:model-effort-menu-{model_key}");
    let option = format!("id:effort-option-{effort_id}");
    for _ in 0..5 {
        open_model_effort_menu_by_click(app, model_key);
        app.wait_for(&option).unwrap();
        app.press(&option).unwrap();
        if app
            .inner
            .wait_for_gone(&menu, Duration::from_millis(500))
            .is_ok()
        {
            return;
        }
    }
    panic!("thinking level `{effort_id}` for `{model_key}` was not selected");
}

/// Stops the daemon and waits until it has written its state for the last time.
/// `shutdown_blocking` returns once the endpoint file is gone, which is before
/// that save; the instance lock is held until after it.
pub(super) fn stop_daemon(dir: &Path) {
    peno_daemon::local::shutdown_blocking(dir);
    if let Ok(lock) = std::fs::File::open(dir.join("daemon.lock")) {
        lock.lock()
            .expect("wait for the daemon to release its lock");
    }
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
