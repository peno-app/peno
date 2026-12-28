//! User-local installation and cancellable subprocesses shared by npm and
//! native downloads. No shell, administrator prompt or workspace configuration.

use std::fs;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, geteuid, kill_process_group};

use super::{InstallError, ProviderKind, ProxyConfig, native, npm};
use crate::agent::{detect, provider::provider};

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
    if geteuid().is_root() {
        return Err(InstallError::Permission);
    }
    let home = std::env::var_os("NSH_PENO_HOME")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or(InstallError::Permission)?;
    let paths: Vec<_> = detect::search_paths()
        .into_iter()
        .filter(|p| p.is_absolute())
        .collect();
    // A different tool named fx must not be mistaken for Vercel fx. Never
    // overwrite it or silently install behind it on PATH.
    if let Some(path) = detect::resolve_program(&provider(kind).program(), &paths) {
        return detect::verify_program(kind, path)
            .map(|_| ())
            .ok_or(InstallError::Conflict);
    }
    let target = home.join(".local/bin").join(kind.command());
    if target.symlink_metadata().is_ok() {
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
    match kind.native_release() {
        Some(release) => native::install(release, &attempt),
        None => npm::install(kind, &attempt),
    }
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
        let mut child = command
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(stderr.try_clone().map_err(io_error)?)
            .spawn()
            .map_err(io_error)?;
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
        // The child is our private group leader and hasn't been reaped yet.
        let _ = kill_process_group(Pid::from_child(&child), Signal::KILL);
        let _ = child.kill();
        let _ = child.wait();
        Err(error)
    }
}
