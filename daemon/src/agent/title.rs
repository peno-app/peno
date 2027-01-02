//! Deterministic session title generation and one-shot provider titles.

pub use peno_daemon_api::agent::title::*;

/// Run a provider's tool-free one-shot title command with a hard timeout and
/// no session persistence. Returns a normalized title or a diagnostic string.
pub async fn generate_title_once(
    kind: crate::agent::provider::ProviderKind,
    cwd: &std::path::Path,
    model: Option<&crate::agent::events::ModelInfo>,
    system_prompt: &str,
    user_prompt: &str,
    proxy: Option<&crate::proxy::ProxyConfig>,
) -> Result<String, String> {
    use std::process::Stdio;
    use std::sync::atomic::{AtomicU64, Ordering};
    use tokio::io::AsyncWriteExt;
    use tokio::process::Command;

    const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);
    const OUTPUT_LIMIT: usize = 64 * 1024;
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);

    let provider = crate::agent::provider::provider(kind);
    let output_path = std::env::temp_dir().join(format!(
        "nsh-title-{}-{}.txt",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    let output_arg = output_path.to_string_lossy().into_owned();
    let invocation = provider
        .title_invocation(system_prompt, user_prompt, model, &output_arg)
        .ok_or_else(|| format!("{} cannot generate a title yet", kind.display_name()))?;
    let working_dir = if cwd.is_dir() {
        cwd.to_path_buf()
    } else {
        std::env::temp_dir()
    };
    let program = super::detect::detected_path(kind).unwrap_or_else(|| provider.program().into());
    let mut command = Command::new(program);
    command
        .args(&invocation.args)
        .current_dir(&working_dir)
        .stdin(if invocation.stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
        .envs(crate::env_overrides::snapshot())
        .env("PATH", super::detect::child_path());
    if let Some(proxy) = proxy {
        command.envs(proxy.env_pairs());
    }
    let (mut child, _tree) = crate::process_tree::spawn_async(&mut command).map_err(|error| {
        let _ = std::fs::remove_file(&output_path);
        format!("failed to start {}: {error}", kind.display_name())
    })?;
    let waited = tokio::time::timeout(TIMEOUT, async {
        if let Some(input) = invocation.stdin.as_deref()
            && let Some(mut stdin) = child.stdin.take()
        {
            stdin.write_all(input.as_bytes()).await?;
            stdin.shutdown().await?;
        }
        child.wait_with_output().await
    })
    .await;
    let output = match waited {
        Err(_) => {
            let _ = std::fs::remove_file(&output_path);
            return Err("title generation timed out".to_owned());
        }
        Ok(Err(error)) => {
            let _ = std::fs::remove_file(&output_path);
            return Err(format!("title process failed: {error}"));
        }
        Ok(Ok(output)) => output,
    };
    if !output.status.success() {
        let _ = std::fs::remove_file(&output_path);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.lines().last().unwrap_or("").trim();
        return Err(if detail.is_empty() {
            format!("{} exited with {}", kind.display_name(), output.status)
        } else {
            format!(
                "{} exited with {}: {detail}",
                kind.display_name(),
                output.status
            )
        });
    }
    let raw = if invocation.read_output_file {
        let text = std::fs::read_to_string(&output_path).unwrap_or_default();
        let _ = std::fs::remove_file(&output_path);
        text
    } else {
        if output.stdout.len() > OUTPUT_LIMIT {
            let _ = std::fs::remove_file(&output_path);
            return Err("title output too large".to_owned());
        }
        String::from_utf8_lossy(&output.stdout).into_owned()
    };
    let raw = provider.parse_title_output(&raw);
    normalize_model_title(&raw, TITLE_MAX_CHARS)
        .ok_or_else(|| "model returned no usable title".to_owned())
}
