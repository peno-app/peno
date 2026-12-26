//! Generic agent process runtime: spawn a provider CLI, write stdin lines,
//! read stdout lines through the provider's adapter, and report events.
//!
//! Nothing here touches UI signals: the caller reads `events` in an
//! engine-thread `spawn()` task and hands them to the reactive store.

use std::path::PathBuf;
use std::process::Stdio;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use super::detect;
use super::events::AgentEvent;
use super::provider::SessionAdapter;

/// Things the child process reports back to the UI side.
#[derive(Debug, Clone)]
pub enum RuntimeEvent {
    /// A provider-neutral event decoded from stdout.
    Agent(AgentEvent),
    /// One stderr line (diagnostics only; the CLI writes `[claude-code:...]` noise).
    Stderr(String),
    /// The child exited, with its exit code.
    Exited(Option<i32>),
    /// The process failed to start (e.g. the CLI binary was not found).
    SpawnFailed(String),
}

/// Write-side handle to the child process: send lines and interrupt. `Clone`.
#[derive(Clone)]
pub struct ChildHandle {
    /// Lines for the child's stdin (without the trailing newline).
    to_child: UnboundedSender<String>,
}

impl ChildHandle {
    /// Send one wire line (no trailing newline).
    pub fn send_line(&self, line: String) {
        let _ = self.to_child.send(line);
    }
}

struct ProcessSpec {
    program: String,
    args: Vec<String>,
    env: Vec<(String, String)>,
    env_unset: Vec<String>,
    cwd: PathBuf,
}

/// Start a provider process (safe to call on the engine thread, during render,
/// or from an event handler). Returns the write handle and the event stream.
pub fn spawn_process(
    program: String,
    args: Vec<String>,
    env: Vec<(String, String)>,
    env_unset: Vec<String>,
    cwd: PathBuf,
    adapter: Box<dyn SessionAdapter>,
) -> (ChildHandle, UnboundedReceiver<RuntimeEvent>) {
    let (events_tx, events_rx) = unbounded_channel::<RuntimeEvent>();
    let (lines_tx, lines_rx) = unbounded_channel::<String>();

    tokio::spawn(supervise(
        ProcessSpec {
            program,
            args,
            env,
            env_unset,
            cwd,
        },
        adapter,
        events_tx,
        lines_rx,
    ));

    (ChildHandle { to_child: lines_tx }, events_rx)
}

async fn supervise(
    spec: ProcessSpec,
    mut adapter: Box<dyn SessionAdapter>,
    events_tx: UnboundedSender<RuntimeEvent>,
    mut lines_rx: UnboundedReceiver<String>,
) {
    let ProcessSpec {
        program,
        args,
        env,
        env_unset,
        cwd,
    } = spec;
    // Merge client-synced environment overrides under explicit launch env so
    // child processes see desktop/test vars without mutating daemon `std::env`.
    let mut merged_env: Vec<(String, String)> =
        crate::env_overrides::snapshot().into_iter().collect();
    for (key, value) in &env {
        if let Some(slot) = merged_env.iter_mut().find(|(existing, _)| existing == key) {
            slot.1 = value.clone();
        } else {
            merged_env.push((key.clone(), value.clone()));
        }
    }
    let child_path = child_path_env(&merged_env, &env_unset);
    log::info!("spawning {program} {args:?} in {}", cwd.display());
    let mut command = Command::new(&program);
    command
        .args(&args)
        .envs(merged_env)
        .current_dir(&cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for key in &env_unset {
        command.env_remove(key);
    }
    if let Some(path) = child_path {
        command.env("PATH", path);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            let _ = events_tx.send(RuntimeEvent::SpawnFailed(format!(
                "Failed to start {program}: {error}"
            )));
            return;
        }
    };
    let Some(mut stdin) = child.stdin.take() else {
        let _ = events_tx.send(RuntimeEvent::SpawnFailed("Failed to open stdin".to_owned()));
        return;
    };
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    // Write stdin: one line per message. Dropping stdin on channel close lets the CLI exit.
    let writer_events = events_tx.clone();
    tokio::spawn(async move {
        while let Some(line) = lines_rx.recv().await {
            if stdin.write_all(line.as_bytes()).await.is_err()
                || stdin.write_all(b"\n").await.is_err()
                || stdin.flush().await.is_err()
            {
                let _ = writer_events.send(RuntimeEvent::Stderr(
                    "Failed to write to the agent process (it may have exited)".to_owned(),
                ));
                break;
            }
        }
    });

    // Read stdout: decode each line with the provider's adapter.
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
                    let decoded = adapter.parse_line(line);
                    if decoded.is_empty() {
                        log::debug!("unhandled agent stdout line: {}", truncate(line, 200));
                    }
                    for event in decoded {
                        if stdout_events.send(RuntimeEvent::Agent(event)).is_err() {
                            return;
                        }
                    }
                }
                Ok(None) => break,
                Err(error) => {
                    let _ = stdout_events.send(RuntimeEvent::Stderr(format!(
                        "Failed to read agent output: {error}"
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

fn child_path_env(env: &[(String, String)], env_unset: &[String]) -> Option<std::ffi::OsString> {
    let overridden = env.iter().any(|(key, _)| key.eq_ignore_ascii_case("PATH"))
        || env_unset.iter().any(|key| key.eq_ignore_ascii_case("PATH"));
    (!overridden).then(detect::child_path)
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
    fn child_path_env_skips_overridden_or_unset_path() {
        assert!(child_path_env(&[], &[]).is_some());
        assert!(child_path_env(&[("PATH".to_owned(), "/custom/bin".to_owned())], &[]).is_none());
        assert!(child_path_env(&[], &["PATH".to_owned()]).is_none());
    }

    struct SilentAdapter;

    impl super::SessionAdapter for SilentAdapter {
        fn parse_line(&mut self, _line: &str) -> Vec<AgentEvent> {
            Vec::new()
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn spawn_process_passes_env_overrides_with_launch_precedence() {
        async fn run_case(script: &str, env: Vec<(String, String)>, unset: Vec<String>) -> String {
            let cwd = std::env::temp_dir();
            let (handle, mut events) = spawn_process(
                "/bin/sh".to_owned(),
                vec!["-c".to_owned(), script.to_owned()],
                env,
                unset,
                cwd,
                Box::new(SilentAdapter),
            );
            let mut stderr = String::new();
            loop {
                match tokio::time::timeout(std::time::Duration::from_secs(5), events.recv()).await {
                    Ok(Some(RuntimeEvent::Stderr(line))) => {
                        if !stderr.is_empty() {
                            stderr.push('\n');
                        }
                        stderr.push_str(&line);
                    }
                    Ok(Some(RuntimeEvent::Exited(_) | RuntimeEvent::SpawnFailed(_))) | Ok(None) => {
                        break;
                    }
                    Ok(Some(RuntimeEvent::Agent(_))) => {}
                    Err(_) => panic!("child process timed out"),
                }
            }
            drop(handle);
            stderr
        }

        struct ResetOverrides;
        impl Drop for ResetOverrides {
            fn drop(&mut self) {
                crate::env_overrides::replace(std::collections::HashMap::new());
            }
        }
        let _guard = crate::env_overrides::test_lock().await;
        let _reset = ResetOverrides;
        crate::env_overrides::replace(std::collections::HashMap::from([
            (
                "PENO_RUNTIME_CHILD_VAR".to_owned(),
                "from-override".to_owned(),
            ),
            (
                "PENO_RUNTIME_UNSET_VAR".to_owned(),
                "must-remove".to_owned(),
            ),
        ]));

        let first = run_case(
            "printf '%s' \"$PENO_RUNTIME_CHILD_VAR\" >&2",
            Vec::new(),
            Vec::new(),
        )
        .await;
        let second = run_case(
            "printf '%s' \"$PENO_RUNTIME_CHILD_VAR\" >&2",
            vec![(
                "PENO_RUNTIME_CHILD_VAR".to_owned(),
                "launch-wins".to_owned(),
            )],
            Vec::new(),
        )
        .await;
        let third = run_case(
            "printf '[%s]' \"$PENO_RUNTIME_UNSET_VAR\" >&2",
            Vec::new(),
            vec!["PENO_RUNTIME_UNSET_VAR".to_owned()],
        )
        .await;
        crate::env_overrides::replace(std::collections::HashMap::new());

        assert_eq!(first, "from-override");
        assert_eq!(second, "launch-wins");
        assert_eq!(third, "[]");
    }
}
