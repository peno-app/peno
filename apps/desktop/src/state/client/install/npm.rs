//! npm installs into a private, per-attempt prefix. Only the expected command
//! is published: a Unix symlink or a Windows npm shim in its original prefix.

use std::fs;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::process::Command;

use super::attempt::{Attempt, io_error};
use super::{InstallError, ProviderKind};
use peno_daemon_api::agent::detect;

fn npm_error(mut stderr: fs::File) -> InstallError {
    // Never show npm logs, registry credentials or full paths in the UI.
    let mut bytes = Vec::new();
    let _ = stderr.rewind();
    let _ = stderr.take(32 * 1024).read_to_end(&mut bytes);
    let log = String::from_utf8_lossy(&bytes);
    if log.contains("EBADENGINE") || log.contains("Unsupported engine") {
        InstallError::NodeVersion
    } else if log.contains("EACCES") || log.contains("EPERM") {
        InstallError::Permission
    } else if [
        "ETIMEDOUT",
        "ENOTFOUND",
        "ECONN",
        "EAI_AGAIN",
        "ENETUNREACH",
        "EHOSTUNREACH",
        "FETCH_ERROR",
    ]
    .iter()
    .any(|code| log.contains(code))
    {
        InstallError::Network
    } else {
        InstallError::Failed
    }
}

pub(super) fn install(kind: ProviderKind, attempt: &Attempt) -> Result<(), InstallError> {
    install_with(
        kind,
        attempt,
        std::env::var_os("NSH_NPM_BIN").map(PathBuf::from),
    )
}

pub(super) fn install_with(
    kind: ProviderKind,
    attempt: &Attempt,
    npm_override: Option<PathBuf>,
) -> Result<(), InstallError> {
    let package = kind.npm_package().ok_or(InstallError::Failed)?;
    let paths = &attempt.paths;
    let home = &attempt.home;
    let npm = match npm_override {
        Some(path) => path,
        None => {
            if detect::find_in_paths("node", paths).is_none() {
                return Err(InstallError::NodeMissing);
            }
            detect::find_in_paths("npm", paths).ok_or(InstallError::NodeMissing)?
        }
    };
    if !npm.is_absolute() || !detect::is_executable(&npm) {
        return Err(InstallError::NodeMissing);
    }
    let root = home.join(".local/share/peno/agents");
    fs::create_dir_all(&root).map_err(io_error)?;
    let prefix = tempfile::Builder::new()
        .prefix(kind.as_str())
        .tempdir_in(root)
        .map_err(io_error)?;
    let mut command = Command::new(npm);
    command
        .current_dir(prefix.path())
        .env_clear()
        .env("HOME", home)
        .env(
            "PATH",
            std::env::join_paths(paths).map_err(|_| InstallError::NodeMissing)?,
        )
        .env("CI", "1");
    #[cfg(windows)]
    {
        // Preserve OS and Node runtime essentials, not arbitrary npm settings,
        // workspace environment, credentials or NODE_OPTIONS.
        for key in [
            "SystemRoot",
            "WINDIR",
            "ComSpec",
            "PATHEXT",
            "TEMP",
            "TMP",
            "APPDATA",
            "LOCALAPPDATA",
            "ProgramFiles",
            "ProgramFiles(x86)",
        ] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        command.env("USERPROFILE", home);
    }
    command
        .args(["install", "--global", "--prefix"])
        .arg(prefix.path())
        .args([
            "--registry=https://registry.npmjs.org/",
            #[cfg(unix)]
            "--userconfig=/dev/null",
            #[cfg(windows)]
            "--userconfig=NUL",
            "--engine-strict",
            "--no-audit",
            "--no-fund",
            "--no-progress",
            "--fetch-retries=1",
        ]);
    if kind == ProviderKind::Pi {
        command.arg("--ignore-scripts");
    }
    command.arg(package);
    attempt.run(&mut command, npm_error)?;
    #[cfg(unix)]
    let executable = prefix.path().join("bin").join(kind.command());
    #[cfg(windows)]
    let executable = prefix.path().join(format!("{}.cmd", kind.command()));
    if !detect::is_executable(&executable) || !inside_prefix(&executable, prefix.path()) {
        return Err(InstallError::Failed);
    }
    attempt.check()?;
    let parent = attempt.target.parent().ok_or(InstallError::Failed)?;
    #[cfg(unix)]
    {
        fs::create_dir_all(parent).map_err(io_error)?;
        std::os::unix::fs::symlink(executable, &attempt.target).map_err(io_error)?;
        let _ = prefix.keep();
    }
    #[cfg(windows)]
    {
        // Move the complete directory on the same volume: Windows cannot
        // replace an existing directory by rename. Never copy a relative shim.
        if executable.is_symlink() || parent.symlink_metadata().is_ok() {
            return Err(InstallError::Conflict);
        }
        fs::rename(prefix.path(), parent).map_err(io_error)?;
        let _ = prefix.keep();
    }
    Ok(())
}

fn inside_prefix(executable: &Path, prefix: &Path) -> bool {
    matches!((executable.canonicalize(), prefix.canonicalize()), (Ok(path), Ok(dir)) if path.starts_with(&dir))
}
