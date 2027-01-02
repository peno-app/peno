//! Provider launch overrides (data re-exported from `peno-daemon-api`).

pub use peno_daemon_api::agent::launch::*;

use super::*;

/// Concrete process launch after applying user overrides over the provider's
/// stock program, arguments and fallback environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchSpec {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub env_unset: Vec<String>,
}

fn env_key_unset(key: &str, unset: &[String]) -> bool {
    unset
        .iter()
        .any(|name| name == key || (cfg!(windows) && name.eq_ignore_ascii_case(key)))
}

pub fn resolve_launch(
    provider: &dyn Provider,
    launch: &LaunchConfig,
    detected_program: Option<String>,
    resume: Option<&str>,
    effort: Option<&str>,
    permission_mode: PermissionMode,
    proxy: Option<&ProxyConfig>,
) -> LaunchSpec {
    let command = parse_launch_command(&launch.command);
    let program = command
        .as_ref()
        .map(|command| command.program.clone())
        .or(detected_program)
        .unwrap_or_else(|| provider.program());
    let mut args = command
        .map(|command| command.prefix_args)
        .unwrap_or_default();
    args.extend(provider.launch_args_for(resume, effort, permission_mode, launch));
    let mut extra = parse_launch_arguments(&launch.arguments).unwrap_or_default();
    if provider.kind() == ProviderKind::OpenCode {
        // OpenCode 2's terminal command carries `--standalone`, which `acp` refuses.
        extra.retain(|arg| arg != "--standalone");
    }
    args.extend(extra);
    let mut env = provider.launch_env_for(launch);
    if let Some(proxy) = proxy {
        for (key, value) in proxy.env_pairs() {
            env.retain(|(existing, _)| existing != &key);
            env.push((key, value));
        }
    }
    let env_unset = provider.launch_env_unset();
    env.retain(|(key, _)| !env_key_unset(key, &env_unset));
    for (key, value) in launch.env_pairs() {
        if env_key_unset(&key, &env_unset) {
            continue;
        }
        env.retain(|(existing, _)| existing != &key);
        env.push((key, value));
    }
    LaunchSpec {
        program,
        args,
        env,
        env_unset,
    }
}

/// Append `@path` references for attachments to the text prompt. Providers
/// with native image blocks use their own override instead.
pub fn prompt_with_attachment_paths(text: &str, attachments: &[InputAttachment]) -> String {
    let lines: Vec<String> = attachments
        .iter()
        .filter_map(|attachment| {
            attachment.path.as_ref().map(|path| {
                if attachment.kind == AttachmentKind::Image {
                    format!("[image: {}] @{}", attachment.name, path)
                } else {
                    format!("@{}", path)
                }
            })
        })
        .collect();
    if lines.is_empty() {
        return text.to_owned();
    }
    let mut prompt = text.to_owned();
    if !prompt.trim().is_empty() {
        prompt.push_str("\n\n");
    }
    prompt.push_str("Attached files:\n");
    for line in lines {
        prompt.push_str("- ");
        prompt.push_str(&line);
        prompt.push('\n');
    }
    prompt.trim_end().to_owned()
}

/// Minimal standard base64 encoder (no external dependency).
pub fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}
