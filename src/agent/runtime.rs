//! Session process: spawn the `claude` CLI, write stdin, read stdout line by line,
//! and turn it into [`RuntimeEvent`]s.
//!
//! Nothing here touches UI signals: the caller reads `events` in an engine-thread
//! `spawn()` task and hands them to the reactive store.

use std::path::PathBuf;
use std::process::Stdio;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use super::protocol::{self, Event};

/// Launch arguments for the child process (verified, see `docs/claude-stream-json.md`).
pub const BASE_ARGS: &[&str] = &[
    "--print",
    "--verbose",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--include-partial-messages",
    "--permission-prompt-tool",
    "stdio",
];

/// Executable: `claude` from PATH by default; tests override it with `NSH_CLAUDE_BIN`.
pub fn claude_program() -> String {
    std::env::var("NSH_CLAUDE_BIN")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "claude".to_owned())
}

pub fn build_args(resume: Option<&str>) -> Vec<String> {
    let mut args: Vec<String> = BASE_ARGS.iter().map(|s| (*s).to_owned()).collect();
    if let Some(id) = resume {
        args.push("--resume".to_owned());
        args.push(id.to_owned());
    }
    args
}

/// Things the child process reports back to the UI side.
#[derive(Debug, Clone)]
pub enum RuntimeEvent {
    /// A parsed protocol event.
    Parsed(Event),
    /// One stderr line (diagnostics only; the CLI writes `[claude-code:...]` noise).
    Stderr(String),
    /// The child exited, with its exit code.
    Exited(Option<i32>),
    /// The process failed to start (e.g. `claude` not found).
    SpawnFailed(String),
}

/// Write-side handle to the child process: send messages, answer approvals, interrupt. `Clone`.
#[derive(Clone)]
pub struct ChildHandle {
    /// JSON lines for the child's stdin (without the trailing newline).
    to_child: UnboundedSender<String>,
}

impl ChildHandle {
    /// Send a user message.
    pub fn send_user_message(&self, text: &str) {
        if let Ok(line) = serde_json::to_string(&protocol::user_message(text)) {
            let _ = self.to_child.send(line);
        }
    }

    /// Send any outbound JSON (approval response, interrupt request, ...).
    pub fn send_json(&self, value: serde_json::Value) {
        if let Ok(line) = serde_json::to_string(&value) {
            let _ = self.to_child.send(line);
        }
    }

    /// Ask the CLI to interrupt the current turn.
    pub fn interrupt(&self) {
        self.send_json(protocol::interrupt_request(&protocol::new_request_id()));
    }
}

/// Start a Claude Code session process (safe to call on the engine thread, during
/// render, or from an event handler). Returns the write handle and the event stream.
pub fn spawn_session(
    cwd: PathBuf,
    resume: Option<String>,
) -> (ChildHandle, UnboundedReceiver<RuntimeEvent>) {
    let (events_tx, events_rx) = unbounded_channel::<RuntimeEvent>();
    let (lines_tx, lines_rx) = unbounded_channel::<String>();

    // Grab a tokio runtime handle, then run the supervisor task on its worker pool.
    nsh_core::element::blocking(move || {
        let handle = tokio::runtime::Handle::current();
        handle.spawn(supervise(cwd, resume, events_tx, lines_rx));
    });

    (ChildHandle { to_child: lines_tx }, events_rx)
}

async fn supervise(
    cwd: PathBuf,
    resume: Option<String>,
    events_tx: UnboundedSender<RuntimeEvent>,
    mut lines_rx: UnboundedReceiver<String>,
) {
    {
        let program = claude_program();
        let args = build_args(resume.as_deref());
        log::info!("spawning {program} {args:?} in {}", cwd.display());
        let mut command = Command::new(&program);
        command
            .args(&args)
            .current_dir(&cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                let _ = events_tx.send(RuntimeEvent::SpawnFailed(format!(
                    "无法启动 {program}：{error}"
                )));
                return;
            }
        };
        let Some(mut stdin) = child.stdin.take() else {
            let _ = events_tx.send(RuntimeEvent::SpawnFailed("无法打开 stdin".to_owned()));
            return;
        };
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        // Write stdin: one JSON line per message. Dropping stdin on channel close lets the CLI exit.
        let writer_events = events_tx.clone();
        tokio::spawn(async move {
            while let Some(line) = lines_rx.recv().await {
                if stdin.write_all(line.as_bytes()).await.is_err()
                    || stdin.write_all(b"\n").await.is_err()
                    || stdin.flush().await.is_err()
                {
                    let _ = writer_events.send(RuntimeEvent::Stderr(
                        "向 Claude Code 写入失败（进程可能已退出）".to_owned(),
                    ));
                    break;
                }
            }
        });

        // Read stdout: parse line by line.
        let stdout_events = events_tx.clone();
        let stdout_task = tokio::spawn(async move {
            let Some(stdout) = stdout else {
                return;
            };
            let mut reader = BufReader::new(stdout).lines();
            loop {
                match reader.next_line().await {
                    Ok(Some(line)) => {
                        let line = line.trim();
                        if line.is_empty() {
                            continue;
                        }
                        let event = protocol::parse_line(line);
                        if matches!(event, Event::Unknown) {
                            log::debug!("claude stdout 未知事件: {}", truncate(line, 200));
                        }
                        if stdout_events.send(RuntimeEvent::Parsed(event)).is_err() {
                            break;
                        }
                    }
                    Ok(None) => break,
                    Err(error) => {
                        let _ = stdout_events.send(RuntimeEvent::Stderr(format!(
                            "读取 Claude Code 输出失败：{error}"
                        )));
                        break;
                    }
                }
            }
        });

        // Read stderr: log noise, forwarded as-is.
        let stderr_events = events_tx.clone();
        let stderr_task = tokio::spawn(async move {
            let Some(stderr) = stderr else {
                return;
            };
            let mut reader = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let _ = stderr_events.send(RuntimeEvent::Stderr(line));
            }
        });

        let status = child.wait().await;
        let _ = stdout_task.await;
        let _ = stderr_task.await;
        let code = match status {
            Ok(status) => status.code(),
            Err(_) => None,
        };
        let _ = events_tx.send(RuntimeEvent::Exited(code));
    }
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        text.chars().take(max).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_include_required_flags_and_optional_resume() {
        let args = build_args(None);
        for flag in [
            "--print",
            "--input-format",
            "stream-json",
            "--output-format",
            "--include-partial-messages",
            "--permission-prompt-tool",
            "stdio",
        ] {
            assert!(args.contains(&flag.to_owned()), "missing {flag}");
        }
        assert!(!args.contains(&"--resume".to_owned()));

        let resumed = build_args(Some("abc-123"));
        let pos = resumed.iter().position(|a| a == "--resume").unwrap();
        assert_eq!(resumed[pos + 1], "abc-123");
    }
}
