use super::*;
use serde::{Deserialize, Serialize};

/// User-provided launch overrides for one provider: a command (program plus
/// literal prefix arguments), extra literal arguments, environment variables
/// and an optional default thinking level. Empty fields keep the provider's
/// stock launch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchConfig {
    pub command: String,
    pub arguments: String,
    pub env: String,
    pub effort: String,
}

impl LaunchConfig {
    pub fn has_command(&self) -> bool {
        !self.command.trim().is_empty()
    }

    pub fn is_configured(&self) -> bool {
        self.has_command()
            || !self.arguments.trim().is_empty()
            || !self.env.trim().is_empty()
            || !self.effort.trim().is_empty()
    }

    pub fn env_pairs(&self) -> Vec<(String, String)> {
        parse_env_lines(&self.env)
    }
}

/// Program and literal arguments parsed from a launch command override.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchCommand {
    pub program: String,
    pub prefix_args: Vec<String>,
}

/// Parse a launch command without invoking a shell. Quotes group tokens;
/// shell operators and expansions are rejected so the value is only a program
/// and literal arguments.
pub fn parse_launch_command(input: &str) -> Option<LaunchCommand> {
    let tokens = tokenize_command(input)?;
    let (program, prefix_args) = tokens.split_first()?;
    if program.trim().is_empty() {
        return None;
    }
    Some(LaunchCommand {
        program: program.clone(),
        prefix_args: prefix_args.to_vec(),
    })
}

/// Parse extra literal launch arguments without invoking a shell.
pub fn parse_launch_arguments(input: &str) -> Option<Vec<String>> {
    if input.trim().is_empty() {
        return Some(Vec::new());
    }
    tokenize_command(input)
}

fn tokenize_command(input: &str) -> Option<Vec<String>> {
    const FORBIDDEN: &[char] = &[
        '$', '`', ';', '|', '&', '>', '<', '(', ')', '{', '}', '\n', '\r', '\0',
    ];
    let mut tokens = Vec::new();
    let mut token = String::new();
    let mut quote: Option<char> = None;
    let mut has_token = false;
    let mut escaped = false;
    for ch in input.chars() {
        if escaped {
            if ch == '\n' || ch == '\0' {
                return None;
            }
            token.push(ch);
            has_token = true;
            escaped = false;
            continue;
        }
        if let Some(active) = quote {
            if ch == active {
                quote = None;
            } else if !cfg!(windows) && ch == '\\' && active == '"' {
                escaped = true;
            } else if FORBIDDEN.contains(&ch) && active == '"' && matches!(ch, '$' | '`') {
                return None;
            } else {
                token.push(ch);
            }
            continue;
        }
        match ch {
            '\\' if !cfg!(windows) => escaped = true,
            '\'' | '"' => {
                quote = Some(ch);
                has_token = true;
            }
            ch if ch.is_whitespace() => {
                if has_token {
                    tokens.push(std::mem::take(&mut token));
                    has_token = false;
                }
            }
            ch if FORBIDDEN.contains(&ch) => return None,
            ch => {
                token.push(ch);
                has_token = true;
            }
        }
    }
    if escaped || quote.is_some() {
        return None;
    }
    if has_token {
        tokens.push(token);
    }
    Some(tokens)
}

/// Parse `KEY=VALUE` entries. Multi-line input uses one entry per line with
/// blank lines and `#` comments ignored; single-line input accepts
/// whitespace-separated entries with quoted values.
pub fn parse_env_lines(input: &str) -> Vec<(String, String)> {
    if !input.contains('\n') {
        let trimmed = input.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            return Vec::new();
        }
        if let Some(tokens) = tokenize_command(trimmed) {
            return tokens
                .into_iter()
                .filter_map(|token| parse_env_pair(&token))
                .collect();
        }
    }
    input
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            parse_env_pair(line)
        })
        .collect()
}

fn parse_env_pair(token: &str) -> Option<(String, String)> {
    let (key, value) = token.split_once('=')?;
    let key = key.trim();
    if key.is_empty() || key.chars().any(char::is_whitespace) {
        return None;
    }
    let value = value.trim();
    let value = value
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .or_else(|| {
            value
                .strip_prefix('\'')
                .and_then(|rest| rest.strip_suffix('\''))
        })
        .unwrap_or(value);
    Some((key.to_owned(), value.to_owned()))
}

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
