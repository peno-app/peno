//! Opt-in idle-sleep prevention owned by the daemon engine.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(windows)]
mod windows;

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
const HELPER_ENV: &str = "NSH_KEEP_AWAKE_BIN"; // test override for the helper binary
const INITIAL_RETRY: Duration = Duration::from_secs(1);
const MAX_RETRY: Duration = Duration::from_secs(30);
/// How often the engine asks the guard to check and retry the helper.
pub const TICK_INTERVAL: Duration = Duration::from_secs(1);

/// Holds a platform sleep-inhibition helper while enabled. A helper that exits
/// unexpectedly is restarted with backoff; dropping the guard releases it.
pub struct KeepAwake {
    enabled: bool,
    child: Option<Child>,
    #[cfg(windows)]
    request: Option<windows::SystemRequest>,
    retry_at: Option<Instant>,
    retry_delay: Duration,
    #[cfg(not(windows))]
    unsupported_logged: bool,
}

impl KeepAwake {
    pub fn new() -> Self {
        Self {
            enabled: false,
            child: None,
            #[cfg(windows)]
            request: None,
            retry_at: None,
            retry_delay: INITIAL_RETRY,
            #[cfg(not(windows))]
            unsupported_logged: false,
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        if self.enabled == enabled {
            return;
        }
        self.enabled = enabled;
        self.retry_at = None;
        self.retry_delay = INITIAL_RETRY;
        if enabled {
            self.start();
        } else {
            self.stop();
        }
    }

    /// Re-check the helper and retry a failed or exited start.
    pub fn tick(&mut self) {
        if !self.enabled {
            return;
        }
        #[cfg(windows)]
        if self.request.is_some() {
            return;
        }
        if let Some(child) = self.child.as_mut() {
            match child.try_wait() {
                Ok(Some(status)) => {
                    log::warn!("peno-daemon: keep-awake helper exited ({status}); restarting");
                    self.child = None;
                    self.schedule_retry();
                }
                Ok(None) => return,
                Err(error) => {
                    log::warn!("peno-daemon: keep-awake helper status failed: {error}");
                    self.child = None;
                    self.schedule_retry();
                }
            }
        }
        if self.retry_at.is_some_and(|at| Instant::now() < at) {
            return;
        }
        self.start();
    }

    fn start(&mut self) {
        if let Some((program, args)) = helper_command() {
            self.spawn_helper(&program, &args);
            return;
        }
        #[cfg(windows)]
        if self.request.is_none() {
            match windows::SystemRequest::new() {
                Ok(request) => {
                    self.request = Some(request);
                    self.retry_at = None;
                    self.retry_delay = INITIAL_RETRY;
                }
                Err(error) => {
                    log::warn!("peno-daemon: cannot inhibit idle sleep: {error}");
                    self.schedule_retry();
                }
            }
        }
        #[cfg(not(windows))]
        self.log_unsupported();
    }

    fn spawn_helper(&mut self, program: &Path, args: &[String]) {
        let mut command = Command::new(program);
        command
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        match command.spawn() {
            Ok(child) => {
                log::info!(
                    "peno-daemon: preventing idle sleep with {} (pid {})",
                    program.display(),
                    child.id()
                );
                self.child = Some(child);
                self.retry_at = None;
                self.retry_delay = INITIAL_RETRY;
            }
            Err(error) => {
                log::warn!(
                    "peno-daemon: cannot start keep-awake helper {}: {error}",
                    program.display()
                );
                self.schedule_retry();
            }
        }
    }

    fn schedule_retry(&mut self) {
        let delay = self.retry_delay;
        self.retry_at = Some(Instant::now() + delay);
        self.retry_delay = (delay * 2).min(MAX_RETRY);
    }

    fn stop(&mut self) {
        self.retry_at = None;
        #[cfg(windows)]
        {
            self.request = None;
        }
        if let Some(mut child) = self.child.take() {
            let id = child.id();
            let _ = child.kill();
            let _ = child.wait();
            log::info!("peno-daemon: released keep-awake helper {id}");
        }
    }

    #[cfg(not(windows))]
    fn log_unsupported(&mut self) {
        if !self.unsupported_logged {
            self.unsupported_logged = true;
            log::warn!("peno-daemon: preventing idle sleep is not supported on this platform");
        }
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        self.enabled = false;
        self.stop();
    }
}

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
fn helper_override() -> Option<PathBuf> {
    std::env::var_os(HELPER_ENV)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

#[cfg(any(target_os = "macos", test))]
fn macos_args(pid: u32) -> Vec<String> {
    // -i prevents idle sleep only (the display may still turn off); -w ties
    // the assertion to this process so an abrupt daemon exit releases it.
    vec!["-i".to_owned(), "-w".to_owned(), pid.to_string()]
}

#[cfg(any(target_os = "linux", test))]
fn linux_args() -> Vec<String> {
    // Piped stdin stays open while the child lives; EOF releases the inhibitor
    // if the daemon exits without running cleanup.
    vec![
        "--what=idle".to_owned(),
        "--mode=block".to_owned(),
        "--who=Peno".to_owned(),
        "--why=Peno remote control is enabled".to_owned(),
        "cat".to_owned(),
    ]
}

#[cfg(target_os = "macos")]
fn helper_command() -> Option<(PathBuf, Vec<String>)> {
    let program = helper_override().unwrap_or_else(|| PathBuf::from("/usr/bin/caffeinate"));
    Some((program, macos_args(std::process::id())))
}

#[cfg(target_os = "linux")]
fn helper_command() -> Option<(PathBuf, Vec<String>)> {
    let program = helper_override().unwrap_or_else(|| PathBuf::from("systemd-inhibit"));
    Some((program, linux_args()))
}

#[cfg(windows)]
fn helper_command() -> Option<(PathBuf, Vec<String>)> {
    helper_override().map(|program| (program, Vec::new()))
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn helper_command() -> Option<(PathBuf, Vec<String>)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn windows_system_request_tracks_enabled_state() {
        let mut guard = KeepAwake::new();
        assert!(guard.request.is_none());
        guard.set_enabled(true);
        assert!(guard.request.is_some());
        guard.tick();
        guard.set_enabled(false);
        assert!(guard.request.is_none());
        assert!(guard.retry_at.is_none());
    }

    #[test]
    fn macos_arguments_prevent_idle_sleep_only() {
        let args = macos_args(42);
        assert_eq!(
            args,
            vec!["-i".to_owned(), "-w".to_owned(), "42".to_owned()]
        );
        assert!(!args.iter().any(|arg| arg == "-d" || arg == "-s"));
    }

    #[test]
    fn linux_arguments_inhibit_idle_sleep() {
        let args = linux_args();
        assert!(args.contains(&"--what=idle".to_owned()));
        assert!(args.contains(&"--mode=block".to_owned()));
        assert_eq!(args.last().map(String::as_str), Some("cat"));
    }
}
