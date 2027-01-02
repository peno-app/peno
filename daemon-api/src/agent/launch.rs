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
