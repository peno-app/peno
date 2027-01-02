//! Local agent CLI detection.
//!
//! Preflight detection: every known provider maps to a command
//! (`claude`, `pi`, `codex`), test/deployment overrides come from
//! `NSH_*_BIN`, and a provider counts as installed when its executable is
//! found and runnable. Besides the process `PATH`, common user install
//! directories are searched so a GUI-launched app (which often gets a minimal
//! PATH) still finds CLIs such as Claude Code or Pi.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::provider::{ProviderKind, program};

/// Marker in `fx --help` that identifies Vercel fx; `fx --version` alone only
/// prints a bare version number, and other unrelated tools may also be named
/// `fx`.
pub const FX_HELP_MARKER: &str = "Fast, native coding agent for the terminal.";

/// Resolve the executable for `kind`, respecting its `NSH_*_BIN` override,
/// and verify the binary identity for providers that share a generic command
/// name.
pub fn detected_path(kind: ProviderKind) -> Option<PathBuf> {
    resolve_agent(kind, &search_paths()).and_then(|path| verify_program(kind, path))
}

/// Keep explicit overrides authoritative. Windows npm shims refer to their prefix
/// via %~dp0, so look up just the approved command, not the whole prefix on PATH.
pub fn resolve_agent(kind: ProviderKind, paths: &[PathBuf]) -> Option<PathBuf> {
    let program = program(kind);
    let found = resolve_program(&program, paths);
    #[cfg(windows)]
    if found.is_none() && program == kind.command() && kind.npm_package().is_some() {
        let shim = install_home()?.join(kind.install_relative_path());
        return is_executable(&shim).then_some(shim);
    }
    found
}

pub fn install_home() -> Option<PathBuf> {
    crate::env_overrides::var_os("NSH_PENO_HOME")
        .or_else(user_home)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

fn user_home() -> Option<std::ffi::OsString> {
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))
    }
    #[cfg(not(windows))]
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
}

/// Verify that a resolved executable really belongs to `kind`.
pub fn verify_program(kind: ProviderKind, path: PathBuf) -> Option<PathBuf> {
    match kind {
        ProviderKind::Fx => is_fx_binary(&path).then_some(path),
        _ => Some(path),
    }
}

/// Whether `path --help` carries fx's identity marker.
pub fn is_fx_binary(path: &Path) -> bool {
    probe_help(path).is_some_and(|help| help.contains(FX_HELP_MARKER))
}

pub fn wait_with_deadline(
    child: &mut std::process::Child,
    timeout: Duration,
) -> Option<std::process::ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

fn read_to_string(mut reader: impl Read) -> String {
    let mut bytes = Vec::new();
    let _ = reader.read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes).into_owned()
}

fn probe_help(path: &Path) -> Option<String> {
    let (mut child, tree) = crate::process_tree::spawn(
        Command::new(path)
            .envs(crate::env_overrides::snapshot())
            .env("PATH", child_path())
            .arg("--help")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )
    .ok()?;
    let stdout = child.stdout.take()?;
    let stderr = child.stderr.take()?;
    let stdout = std::thread::spawn(move || read_to_string(stdout));
    let stderr = std::thread::spawn(move || read_to_string(stderr));
    let status = wait_with_deadline(&mut child, Duration::from_secs(2))?;
    tree.finish();
    if !status.success() {
        return None;
    }
    Some(format!("{}\n{}", stdout.join().ok()?, stderr.join().ok()?))
}

/// Resolve `program` (absolute/relative path or bare command name).
pub fn resolve_program(program: &str, paths: &[PathBuf]) -> Option<PathBuf> {
    let program = program.trim();
    if program.is_empty() {
        return None;
    }
    let expanded = expand_tilde(program);
    if contains_separator(&expanded) {
        let candidate = PathBuf::from(&expanded);
        return executable_path(candidate);
    }
    find_in_paths(&expanded, paths)
}

/// Find a bare command name in `paths`, returning the first executable match.
pub fn find_in_paths(program: &str, paths: &[PathBuf]) -> Option<PathBuf> {
    if program.is_empty() {
        return None;
    }
    paths.iter().find_map(|dir| {
        let candidate = if dir.as_os_str().is_empty() {
            PathBuf::from(program)
        } else {
            dir.join(program)
        };
        executable_path(candidate)
    })
}

#[cfg(windows)]
const WINDOWS_EXTENSIONS: [&str; 4] = ["exe", "com", "cmd", "bat"];

fn executable_path(candidate: PathBuf) -> Option<PathBuf> {
    // npm also produces extensionless POSIX scripts and PowerShell shims.
    // Neither is directly launchable with std::process::Command on Windows.
    #[cfg(windows)]
    if candidate.extension().is_none() {
        return WINDOWS_EXTENSIONS
            .into_iter()
            .map(|ext| candidate.with_extension(ext))
            .find(|path| is_executable(path));
    }
    is_executable(&candidate).then_some(candidate)
}

/// Whether `path` is an executable regular file.
pub fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(windows)]
    {
        path.extension().is_some_and(|ext| {
            WINDOWS_EXTENSIONS
                .iter()
                .any(|allowed| ext.eq_ignore_ascii_case(std::ffi::OsStr::new(allowed)))
        })
    }
    #[cfg(not(any(unix, windows)))]
    {
        true
    }
}

/// Ask an installed CLI for its version by running `<path> --version`.
/// Returns the first non-empty output line, or `None` when the command fails,
/// times out, or prints nothing usable.
pub fn probe_version(path: &Path) -> Option<String> {
    let (mut child, tree) = crate::process_tree::spawn(
        Command::new(path)
            .envs(crate::env_overrides::snapshot())
            .env("PATH", child_path())
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null()),
    )
    .ok()?;
    let stdout = child.stdout.take()?;
    let output = std::thread::spawn(move || read_to_string(stdout));
    let status = wait_with_deadline(&mut child, Duration::from_secs(2))?;
    tree.finish();
    if !status.success() {
        return None;
    }
    let output = output.join().ok()?;
    parse_version_output(&output)
}

/// Extract a compact one-line version label from CLI `--version` output.
pub fn parse_version_output(output: &str) -> Option<String> {
    for line in output.lines() {
        // Drop ANSI escape sequences and surrounding control characters.
        let mut cleaned = String::new();
        let mut chars = line.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '\u{1b}' {
                if matches!(chars.peek(), Some('[')) {
                    chars.next();
                    for next in chars.by_ref() {
                        if ('@'..='~').contains(&next) {
                            break;
                        }
                    }
                }
                continue;
            }
            if !ch.is_control() {
                cleaned.push(ch);
            }
        }
        let cleaned = cleaned.trim();
        if !cleaned.is_empty() {
            return Some(cleaned.chars().take(80).collect());
        }
    }
    None
}

/// Directories searched for bare provider commands.
pub fn search_paths() -> Vec<PathBuf> {
    let base: Vec<PathBuf> = crate::env_overrides::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    search_paths_with(&base)
}

/// Search directories with `base` entries first, then the common user/tool
/// install locations.
pub fn search_paths_with(base: &[PathBuf]) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut push = |dir: PathBuf| {
        // Do not resolve Windows executables relative to a workspace.
        if cfg!(windows) && !dir.is_absolute() {
            return;
        }
        if !dir.as_os_str().is_empty() && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    };

    for dir in base {
        push(dir.clone());
    }

    // GUI apps often launch with a minimal PATH; check the
    // common user/tool install locations explicitly, matching what an
    // interactive shell's PATH would make visible.
    if let Some(home) = user_home() {
        let home = PathBuf::from(home);
        for relative in [
            ".local/bin",
            ".opencode/bin",
            ".bun/bin",
            ".npm-global/bin",
            ".cargo/bin",
            ".volta/bin",
            "bin",
            "Library/pnpm",
        ] {
            push(home.join(relative));
        }
    }
    #[cfg(windows)]
    for (key, subdir) in [
        ("APPDATA", "npm"),
        ("ProgramFiles", "nodejs"),
        ("ProgramFiles(x86)", "nodejs"),
        ("LOCALAPPDATA", "Programs/nodejs"),
    ] {
        if let Some(base) = std::env::var_os(key) {
            push(PathBuf::from(base).join(subdir));
        }
    }
    #[cfg(unix)]
    for absolute in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"] {
        push(PathBuf::from(absolute));
    }
    dirs
}

/// `PATH` for provider children: search directories joined with the platform
/// separator. Script-based CLIs (`#!/usr/bin/env node`) resolve their
/// interpreter through this even when the daemon itself was started by a
/// GUI app with a minimal PATH.
pub fn child_path() -> std::ffi::OsString {
    std::env::join_paths(search_paths())
        .unwrap_or_else(|_| crate::env_overrides::var_os("PATH").unwrap_or_default())
}

/// `PATH` built from explicit base entries plus the search directories.
pub fn child_path_with(base: &[PathBuf]) -> std::ffi::OsString {
    std::env::join_paths(search_paths_with(base))
        .or_else(|_| std::env::join_paths(base))
        .unwrap_or_default()
}

fn expand_tilde(program: &str) -> String {
    if program == "~" {
        return user_home()
            .map(|home| PathBuf::from(home).to_string_lossy().into_owned())
            .unwrap_or_else(|| program.to_owned());
    }
    if let Some(rest) = program
        .strip_prefix("~/")
        .or_else(|| program.strip_prefix("~\\"))
        && let Some(home) = user_home()
    {
        return PathBuf::from(home)
            .join(rest)
            .to_string_lossy()
            .into_owned();
    }
    program.to_owned()
}

fn contains_separator(program: &str) -> bool {
    program.contains('/') || (cfg!(windows) && program.contains('\\'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    static TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    #[cfg(windows)]
    async fn test_lock() -> tokio::sync::MutexGuard<'static, ()> {
        TEST_LOCK.lock().await
    }

    struct TestTemp(tempfile::TempDir);

    impl std::ops::Deref for TestTemp {
        type Target = Path;

        fn deref(&self) -> &Path {
            self.0.path()
        }
    }

    impl AsRef<Path> for TestTemp {
        fn as_ref(&self) -> &Path {
            self.0.path()
        }
    }

    fn temp_dir(tag: &str) -> TestTemp {
        TestTemp(
            tempfile::Builder::new()
                .prefix(&format!("agent-detect-{tag}-"))
                .tempdir()
                .expect("temp dir"),
        )
    }

    #[cfg(unix)]
    fn write_executable(path: &Path, executable: bool) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(path, "#!/bin/sh\necho ok\n").unwrap();
        let mode = if executable { 0o755 } else { 0o644 };
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn windows_managed_shim_is_a_fallback_and_never_overrides_explicit_paths() {
        let _guard = test_lock().await;
        let dir = tempfile::tempdir().unwrap();
        let kind = ProviderKind::Codex;
        let shim = dir.path().join(kind.install_relative_path());
        std::fs::create_dir_all(shim.parent().unwrap()).unwrap();
        std::fs::write(&shim, "fixture").unwrap();
        let mut vars = std::collections::HashMap::from([
            ("NSH_PENO_HOME".to_owned(), dir.path().display().to_string()),
            ("NSH_CODEX_BIN".to_owned(), kind.command().to_owned()),
        ]);
        crate::env_overrides::replace(vars.clone());
        assert_eq!(resolve_agent(kind, &[]), Some(shim));
        let exe = dir.path().join("codex.exe");
        std::fs::write(&exe, "fixture").unwrap();
        assert_eq!(resolve_agent(kind, &[dir.path().to_owned()]), Some(exe));
        vars.insert(
            "NSH_CODEX_BIN".to_owned(),
            dir.path().join("absent.exe").display().to_string(),
        );
        crate::env_overrides::replace(vars);
        assert_eq!(resolve_agent(kind, &[]), None);
        crate::env_overrides::clear();
    }

    #[cfg(windows)]
    #[test]
    fn windows_prefers_runnable_files_in_path_order() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let paths = [dir.path().to_owned(), other.path().to_owned()];
        for name in ["npm", "npm.ps1", "npm.cmd"] {
            std::fs::write(dir.path().join(name), "fixture").unwrap();
        }
        std::fs::write(other.path().join("npm.exe"), "fixture").unwrap();
        assert_eq!(
            find_in_paths("npm", &paths),
            Some(dir.path().join("npm.cmd"))
        );
        assert_eq!(find_in_paths("npm.ps1", &paths), None);
        assert_eq!(
            resolve_program(&dir.path().join("npm").to_string_lossy(), &[]),
            Some(dir.path().join("npm.cmd"))
        );
        std::fs::write(dir.path().join("npm.exe"), "fixture").unwrap();
        assert_eq!(
            find_in_paths("npm", &paths),
            Some(dir.path().join("npm.exe"))
        );
    }

    #[test]
    fn finds_executable_on_path_and_ignores_non_executable() {
        let dir = temp_dir("path");
        let name = format!("fake-agent{}", std::env::consts::EXE_SUFFIX);
        #[cfg(unix)]
        {
            write_executable(&dir.join(&name), true);
            write_executable(&dir.join("not-runnable"), false);
        }
        #[cfg(not(unix))]
        {
            std::fs::write(dir.join(&name), "ok").unwrap();
            std::fs::write(dir.join("not-runnable"), "ok").unwrap();
        }

        let paths = vec![dir.to_path_buf(), temp_dir("other").to_path_buf()];
        assert_eq!(find_in_paths("fake-agent", &paths), Some(dir.join(&name)));
        assert_eq!(find_in_paths("missing", &paths), None);
        #[cfg(unix)]
        assert_eq!(find_in_paths("not-runnable", &paths), None);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolves_explicit_program_path() {
        let dir = temp_dir("explicit");
        let exe = dir.join(format!("custom-claude{}", std::env::consts::EXE_SUFFIX));
        #[cfg(unix)]
        write_executable(&exe, true);
        #[cfg(not(unix))]
        std::fs::write(&exe, "ok").unwrap();

        let exe_text = exe.to_string_lossy().into_owned();
        assert_eq!(resolve_program(&exe_text, &[]), Some(exe.clone()));
        assert_eq!(resolve_program("", &[]), None);
        assert_eq!(
            resolve_program(&dir.join("missing").to_string_lossy(), &[]),
            None
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn detects_fixture_providers_via_env_paths() {
        // Pure filesystem checks: no process spawning.
        let dir = temp_dir("providers");
        #[cfg(unix)]
        for name in [
            "claude",
            "pi",
            "codex",
            "qodercli",
            "codebuddy",
            "agy",
            "command-code",
            "opencode",
            "dsh",
            "fx",
        ] {
            write_executable(&dir.join(name), true);
        }
        #[cfg(not(unix))]
        for name in [
            "claude",
            "pi",
            "codex",
            "qodercli",
            "codebuddy",
            "agy",
            "command-code",
            "opencode",
            "dsh",
            "fx",
        ] {
            std::fs::write(
                dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)),
                "ok",
            )
            .unwrap();
        }
        let paths = vec![dir.to_path_buf()];
        for kind in super::super::provider::ALL_PROVIDERS {
            assert!(
                find_in_paths(kind.command(), &paths).is_some(),
                "{} should be found",
                kind.as_str()
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn child_path_appends_search_dirs_without_duplicates() {
        let base = vec![
            PathBuf::from("/usr/bin"),
            PathBuf::from("/bin"),
            PathBuf::from("/opt/homebrew/bin"),
        ];
        let path = child_path_with(&base);
        let entries: Vec<PathBuf> = std::env::split_paths(&path).collect();
        assert_eq!(entries[0], PathBuf::from("/usr/bin"));
        assert_eq!(entries[1], PathBuf::from("/bin"));
        assert!(entries.contains(&PathBuf::from("/usr/local/bin")));
        assert_eq!(
            entries
                .iter()
                .filter(|entry| *entry == &PathBuf::from("/opt/homebrew/bin"))
                .count(),
            1
        );
    }

    #[cfg(unix)]
    #[test]
    fn verifies_fx_binary_by_help_marker() {
        let dir = temp_dir("fx-identity");
        let real = dir.join("fx");
        std::fs::write(
            &real,
            "#!/bin/sh\necho '𝒇x v0.0.19'\necho 'Fast, native coding agent for the terminal.'\n",
        )
        .unwrap();
        let impostor = dir.join("fx-other");
        std::fs::write(&impostor, "#!/bin/sh\necho 'fx 35.0.0 - JSON viewer'\n").unwrap();
        let failing = dir.join("fx-failing");
        std::fs::write(
            &failing,
            "#!/bin/sh\necho 'Fast, native coding agent for the terminal.' >&2\nexit 1\n",
        )
        .unwrap();
        for path in [&real, &impostor, &failing] {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert!(is_fx_binary(&real));
        assert!(!is_fx_binary(&impostor));
        assert!(!is_fx_binary(&failing));
        assert_eq!(verify_program(ProviderKind::Fx, real.clone()), Some(real));
        assert_eq!(verify_program(ProviderKind::Fx, impostor), None);
        assert_eq!(
            verify_program(ProviderKind::Claude, dir.join("fx-other")),
            Some(dir.join("fx-other"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
