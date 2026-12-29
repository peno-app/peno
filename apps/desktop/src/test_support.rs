//! Test-only temp paths that clean themselves up on drop.

#![allow(dead_code)]

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tempfile::TempDir;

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

/// Temp directory removed once every clone is dropped.
#[derive(Clone, Debug)]
pub(crate) struct TestTemp {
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

    /// A path inside this temp directory that keeps the directory alive.
    pub fn child(&self, rel: impl AsRef<Path>) -> TestPath {
        TestPath {
            _guard: self.clone(),
            path: self.path().join(rel),
        }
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

/// Path inside a [`TestTemp`] that keeps the directory alive until dropped.
#[derive(Clone, Debug)]
pub(crate) struct TestPath {
    _guard: TestTemp,
    path: PathBuf,
}

impl TestPath {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Deref for TestPath {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for TestPath {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<std::ffi::OsStr> for TestPath {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.path.as_os_str()
    }
}

/// Test log file removed once every clone is dropped.
#[derive(Clone, Debug)]
pub(crate) struct TestLog {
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

pub(crate) fn temp_dir(tag: &str) -> TestTemp {
    TestTemp::new(tag)
}

#[allow(dead_code)]
pub(crate) fn temp_log(tag: &str) -> TestLog {
    TestLog::new(tag)
}
