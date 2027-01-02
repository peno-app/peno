//! User-local installation and cancellable subprocesses shared by npm and
//! native downloads. No shell command strings, elevation or workspace configuration.

use std::fs;
use std::io;
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

#[cfg(unix)]
use rustix::process::{Pid, Signal, geteuid, kill_process_group};

use super::{InstallError, ProviderKind, ProxyConfig, npm};
use peno_daemon_api::agent::detect;

pub(super) fn io_error(error: io::Error) -> InstallError {
    match error.kind() {
        io::ErrorKind::AlreadyExists => InstallError::Conflict,
        io::ErrorKind::PermissionDenied => InstallError::Permission,
        _ => InstallError::Failed,
    }
}

pub(super) struct Attempt {
    pub home: PathBuf,
    pub target: PathBuf,
    pub paths: Vec<PathBuf>,
    proxy: Option<ProxyConfig>,
    cancel: Receiver<()>,
    deadline: Instant,
}

pub(super) fn install(
    kind: ProviderKind,
    proxy: Option<ProxyConfig>,
    cancel: Receiver<()>,
) -> Result<(), InstallError> {
    #[cfg(unix)]
    let elevated = geteuid().is_root();
    #[cfg(windows)]
    let elevated = peno_daemon_api::windows::is_elevated().map_err(io_error)?;
    if elevated {
        return Err(InstallError::Permission);
    }
    let home = detect::install_home().ok_or(InstallError::Permission)?;
    let paths: Vec<_> = detect::search_paths()
        .into_iter()
        .filter(|p| p.is_absolute())
        .collect();
    // A different tool named fx must not be mistaken for Vercel fx. Never
    // overwrite it or silently install behind it on PATH.
    if let Some(path) = detect::resolve_agent(kind, &paths) {
        return detect::verify_program(kind, path)
            .map(|_| ())
            .ok_or(InstallError::Conflict);
    }
    let target = home.join(kind.install_relative_path());
    #[cfg(windows)]
    let destination = target.parent().ok_or(InstallError::Failed)?;
    #[cfg(unix)]
    let destination = &target;
    if destination.symlink_metadata().is_ok() {
        return Err(InstallError::Conflict);
    }
    let attempt = Attempt {
        home,
        target,
        paths,
        proxy,
        cancel,
        deadline: Instant::now() + Duration::from_secs(300),
    };
    #[cfg(unix)]
    if let Some(release) = kind.native_release() {
        return super::native::install(release, &attempt);
    }
    npm::install(kind, &attempt)
}

impl Attempt {
    pub fn check(&self) -> Result<(), InstallError> {
        if self.cancel.try_recv() != Err(TryRecvError::Empty) {
            return Err(InstallError::Failed);
        }
        if Instant::now() >= self.deadline {
            return Err(InstallError::Network);
        }
        Ok(())
    }

    pub fn run(
        &self,
        command: &mut Command,
        failure: fn(fs::File) -> InstallError,
    ) -> Result<(), InstallError> {
        self.check()?;
        if let Some(proxy) = &self.proxy {
            command.envs(proxy.env_pairs());
        } else {
            for key in [
                "HTTPS_PROXY",
                "HTTP_PROXY",
                "NO_PROXY",
                "https_proxy",
                "http_proxy",
                "no_proxy",
            ] {
                if let Some(value) = std::env::var_os(key) {
                    command.env(key, value);
                }
            }
        }
        // An anonymous file avoids backpressure on inherited pipes.
        let stderr = tempfile::tempfile().map_err(io_error)?;
        #[cfg(unix)]
        command.process_group(0);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(stderr.try_clone().map_err(io_error)?);
        let (mut child, tree) = peno_daemon_api::process_tree::spawn(command).map_err(io_error)?;
        let error = loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    return if status.success() {
                        Ok(())
                    } else {
                        Err(failure(stderr))
                    };
                }
                Err(error) => break io_error(error),
                Ok(None) => {}
            }
            if Instant::now() >= self.deadline {
                break InstallError::Network;
            }
            if !matches!(
                self.cancel.recv_timeout(Duration::from_millis(80)),
                Err(RecvTimeoutError::Timeout)
            ) {
                break InstallError::Failed;
            }
        };
        tree.finish();
        // The child is our private group leader and hasn't been reaped yet.
        #[cfg(unix)]
        let _ = kill_process_group(Pid::from_child(&child), Signal::KILL);
        let _ = child.kill();
        let _ = child.wait();
        Err(error)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn windows_npm_publishes_only_a_complete_prefix_and_cleans_up_on_cancel() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("profile with spaces");
        let kind = ProviderKind::Codex;
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-npm.cmd");
        let (tx, cancel) = mpsc::channel();
        let attempt = Attempt {
            target: home.join(kind.install_relative_path()),
            home: home.clone(),
            paths: detect::search_paths(),
            proxy: None,
            cancel,
            deadline: Instant::now() + Duration::from_secs(15),
        };
        let run = |attempt: &Attempt| npm::install_with(kind, attempt, Some(fixture.clone()));
        assert!(super::super::can_install(kind));
        assert!(!super::super::can_install(ProviderKind::Antigravity));
        assert!(!super::super::can_install(ProviderKind::Fx));
        fs::create_dir_all(&home).unwrap();
        fs::write(home.join("no-bin"), []).unwrap();
        assert_eq!(run(&attempt), Err(InstallError::Failed));
        assert!(!attempt.target.exists());
        fs::remove_file(home.join("no-bin")).unwrap();
        run(&attempt).unwrap();
        assert_eq!(
            detect::probe_version(&attempt.target).as_deref(),
            Some("fixture-version")
        );
        assert_eq!(run(&attempt), Err(InstallError::Conflict));
        fs::remove_dir_all(attempt.target.parent().unwrap()).unwrap();
        fs::write(home.join("hold"), []).unwrap();
        let marker = home.join("started");
        let cancel = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !marker.exists() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(marker.exists());
            drop(tx);
        });
        assert_eq!(run(&attempt), Err(InstallError::Failed));
        cancel.join().unwrap();
        assert_eq!(
            fs::read_dir(home.join(".local/share/peno/agents"))
                .unwrap()
                .count(),
            0
        );
    }
}
