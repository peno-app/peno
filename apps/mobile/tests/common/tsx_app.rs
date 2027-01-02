//! The app as users run it: `App.tsx` built by `nsh build` and mounted on the
//! crate's native modules.
//!
//! The bundle is built by the CLI, not by `nsh-testing`'s `bundle` feature:
//! that feature pulls in rolldown, which turns on serde_json's
//! `arbitrary_precision` for the whole test build and changes how daemon
//! frames deserialize.

// Each integration test compiles this shared module into its own binary, and
// not every binary exercises the JS-error capture helpers.
#![allow(dead_code)]

use std::path::Path;
use std::sync::{Mutex, MutexGuard, Once, OnceLock};

use nsh_core::element::Registry;
use nsh_engine::{Bundle, EngineConfig};

static JS_ERRORS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static TEST_LOCK: Mutex<()> = Mutex::new(());
static LOGGER: Once = Once::new();

struct JsErrorLogger;

impl log::Log for JsErrorLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        (metadata.target() == "js" && metadata.level() <= log::Level::Error)
            || (metadata.target() == "nsh_core::reactive" && metadata.level() <= log::Level::Warn)
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            JS_ERRORS
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .push(record.args().to_string());
        }
    }

    fn flush(&self) {}
}

/// Serializes tests that assert on JS runtime errors and reactive warnings,
/// and starts capturing them.
pub fn capture_js_errors() -> MutexGuard<'static, ()> {
    LOGGER.call_once(|| {
        let _ = log::set_logger(&JsErrorLogger);
        log::set_max_level(log::LevelFilter::Warn);
    });
    let guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    JS_ERRORS
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    guard
}

/// Fails if the JS runtime reported an unhandled rejection or error, or NSH
/// reported a reactive warning (such as a signal written inside an effect).
pub fn assert_no_js_errors() {
    let errors = JS_ERRORS
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    assert!(
        errors.is_empty(),
        "JS runtime errors / reactive warnings: {}",
        errors.join("; ")
    );
}

/// An engine config for the TSX entry. Built once per test binary.
pub fn app_config() -> EngineConfig {
    static APP: OnceLock<Bundle> = OnceLock::new();
    let app = APP.get_or_init(build);
    EngineConfig {
        ui_sets: ui_sets(),
        ..EngineConfig::new(app.clone())
    }
}

/// The host's UI sets, made once per test thread. A set owns the fakes its
/// platform services install, and two live apps must share those instances:
/// otherwise the second one waits for the first to be dropped.
fn ui_sets() -> Vec<Registry> {
    thread_local! {
        static SETS: [Registry; 5] = [
            nsh_base::registry(),
            nsh_app_peno_mobile::registry(),
            nsh_extra::registry(),
            nsh_icon::registry(),
            nsh_scanner::registry(),
        ];
    }
    SETS.with(|sets| sets.to_vec())
}

fn build() -> Bundle {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = root
        .join("target/tsx-test")
        .join(std::process::id().to_string());
    let status = std::process::Command::new("nsh")
        .arg("build")
        .arg(root)
        .arg("--out")
        .arg(&out)
        .status()
        .expect("run `nsh build`: install the nsh CLI named in .nsh_version");
    assert!(status.success(), "`nsh build` failed");
    let bundle = Bundle::read(&out.join("bundle.js")).expect("read the built bundle");
    let _ = std::fs::remove_dir_all(&out);
    bundle
}
