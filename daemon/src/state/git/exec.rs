//! Run the local `git` CLI with a deadline for branch operations.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::i18n::tr;

const GIT_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GitOutput {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Program used for Git commands; `NSH_GIT_BIN` overrides it in tests.
fn git_program() -> String {
    crate::env_overrides::var("NSH_GIT_BIN")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "git".to_owned())
}

/// Run `git <args>` in `dir`; stdin is closed and terminal prompts are
/// disabled so the command can never wait on the user.
pub(super) fn run_git(dir: &Path, args: &[&str]) -> Result<GitOutput, String> {
    let program = git_program();
    let mut child = Command::new(&program)
        .args(args)
        .current_dir(dir)
        .envs(crate::env_overrides::snapshot())
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("{}: {error}", tr("Couldn't run git", "无法运行 git")))?;
    // Drain both pipes on reader threads so a large listing can never block
    // the child while we poll for exit.
    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    let stdout_reader = std::thread::spawn(move || {
        let mut buffer = Vec::new();
        if let Some(pipe) = stdout_pipe.as_mut() {
            let _ = pipe.read_to_end(&mut buffer);
        }
        buffer
    });
    let stderr_reader = std::thread::spawn(move || {
        let mut buffer = Vec::new();
        if let Some(pipe) = stderr_pipe.as_mut() {
            let _ = pipe.read_to_end(&mut buffer);
        }
        buffer
    });
    let deadline = Instant::now() + GIT_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_reader.join();
                    let _ = stderr_reader.join();
                    return Err(tr("Git timed out", "Git 命令超时").to_owned());
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(format!(
                    "{}: {error}",
                    tr("Couldn't wait for git", "无法等待 git 完成")
                ));
            }
        }
    };
    let stdout = stdout_reader.join().unwrap_or_default();
    let stderr = stderr_reader.join().unwrap_or_default();
    Ok(GitOutput {
        success: status.success(),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    })
}

/// The most useful line of a failed Git command's output: Git's own
/// `fatal:`/`error:` line when present, otherwise the last non-empty line.
pub(super) fn failure_detail(output: &GitOutput) -> String {
    let text = if output.stderr.trim().is_empty() {
        &output.stdout
    } else {
        &output.stderr
    };
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let detail = lines
        .iter()
        .find(|line| line.starts_with("fatal:") || line.starts_with("error:"))
        .or_else(|| lines.last())
        .copied()
        .unwrap_or("git failed");
    detail.chars().take(240).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(stderr: &str, stdout: &str) -> GitOutput {
        GitOutput {
            success: false,
            stdout: stdout.to_owned(),
            stderr: stderr.to_owned(),
        }
    }

    #[test]
    fn failure_detail_prefers_git_error_lines() {
        let out = output(
            "Switched to branch 'main'\nhint: something\nfatal: a branch named 'x' already exists\n",
            "",
        );
        assert_eq!(
            failure_detail(&out),
            "fatal: a branch named 'x' already exists"
        );
    }

    #[test]
    fn failure_detail_falls_back_to_last_line_or_stdout() {
        assert_eq!(
            failure_detail(&output("line one\nline two\n", "")),
            "line two"
        );
        assert_eq!(
            failure_detail(&output("", "error: bad pathspec\n")),
            "error: bad pathspec"
        );
        assert_eq!(failure_detail(&output("", "")), "git failed");
    }

    #[test]
    fn failure_detail_caps_long_output() {
        let long = format!("fatal: {}", "x".repeat(400));
        assert_eq!(failure_detail(&output(&long, "")).chars().count(), 240);
    }
}
