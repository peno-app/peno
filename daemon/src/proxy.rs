//! Explicit HTTP proxy settings shared by quota requests and agent processes.

use std::fmt;

const PROXY_URL_MAX_LENGTH: usize = 2048;
const SUPPORTED_PROTOCOLS: &[&str] = &[
    "http", "https", "socks", "socks4", "socks4a", "socks5", "socks5h",
];
const LOOPBACK_BYPASS: &[&str] = &["localhost", "127.0.0.1", "::1"];

/// Why a typed proxy URL cannot be saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyUrlError {
    TooLong,
    Invalid,
    UnsupportedProtocol,
    MissingHost,
}

impl ProxyUrlError {
    pub fn message(self) -> &'static str {
        match self {
            Self::TooLong => "Proxy URL is too long.",
            Self::Invalid => "Enter a valid proxy URL.",
            Self::UnsupportedProtocol => "Use an http, https, socks, socks4, or socks5 proxy URL.",
            Self::MissingHost => "Proxy URL must include a host.",
        }
    }
}

impl fmt::Display for ProxyUrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

/// Trim and validate a proxy URL; empty input clears the explicit proxy.
pub fn normalize_proxy_url(value: &str) -> Result<String, ProxyUrlError> {
    let text = value.trim();
    if text.is_empty() {
        return Ok(String::new());
    }
    if text.len() > PROXY_URL_MAX_LENGTH {
        return Err(ProxyUrlError::TooLong);
    }
    if text
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '\\'))
    {
        return Err(ProxyUrlError::Invalid);
    }
    let (scheme, rest) = match text.split_once("://") {
        Some((scheme, rest)) => (scheme.to_ascii_lowercase(), rest),
        None => ("http".to_owned(), text),
    };
    if !SUPPORTED_PROTOCOLS.contains(&scheme.as_str()) {
        return Err(ProxyUrlError::UnsupportedProtocol);
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    validate_authority(authority)?;
    let normalized = format!("{scheme}://{authority}");
    ureq::Proxy::new(&normalized).map_err(|_| ProxyUrlError::Invalid)?;
    Ok(normalized)
}

fn validate_authority(authority: &str) -> Result<(), ProxyUrlError> {
    if authority.is_empty() {
        return Err(ProxyUrlError::MissingHost);
    }
    let hostport = authority
        .rsplit_once('@')
        .map_or(authority, |(_, hostport)| hostport);
    if hostport.is_empty() {
        return Err(ProxyUrlError::MissingHost);
    }
    if let Some(rest) = hostport.strip_prefix('[') {
        let Some((host, tail)) = rest.split_once(']') else {
            return Err(ProxyUrlError::Invalid);
        };
        if host.is_empty() {
            return Err(ProxyUrlError::MissingHost);
        }
        if !tail.is_empty() {
            let Some(port) = tail.strip_prefix(':') else {
                return Err(ProxyUrlError::Invalid);
            };
            validate_port(port)?;
        }
        return Ok(());
    }
    let (host, port) = match hostport.rsplit_once(':') {
        Some((host, port)) => {
            if host.contains(':') {
                return Err(ProxyUrlError::Invalid);
            }
            (host, Some(port))
        }
        None => (hostport, None),
    };
    if host.is_empty() {
        return Err(ProxyUrlError::MissingHost);
    }
    if let Some(port) = port {
        validate_port(port)?;
    }
    Ok(())
}

fn validate_port(port: &str) -> Result<(), ProxyUrlError> {
    if port.is_empty() || !port.chars().all(|ch| ch.is_ascii_digit()) {
        return Err(ProxyUrlError::Invalid);
    }
    let port: u32 = port.parse().map_err(|_| ProxyUrlError::Invalid)?;
    if !(1..=65_535).contains(&port) {
        return Err(ProxyUrlError::Invalid);
    }
    Ok(())
}

/// Normalize a comma/semicolon/newline separated proxy bypass list.
pub fn normalize_bypass_rules(value: &str) -> String {
    let mut rules: Vec<String> = Vec::new();
    for part in value.split([',', ';', '\n', '\r']) {
        let rule = part.trim();
        if !rule.is_empty() && !rules.iter().any(|existing| existing == rule) {
            rules.push(rule.to_owned());
        }
    }
    rules.join(",")
}

/// Effective explicit proxy for quota requests and spawned agent processes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyConfig {
    url: String,
    bypass: Vec<String>,
}

impl ProxyConfig {
    /// Build a proxy config from saved settings; empty or invalid URL disables it.
    pub fn from_settings(url: &str, bypass: &str) -> Option<Self> {
        let url = normalize_proxy_url(url).ok()?;
        if url.is_empty() {
            return None;
        }
        let bypass = normalize_bypass_rules(bypass)
            .split(',')
            .filter(|rule| !rule.is_empty() && !LOOPBACK_BYPASS.contains(rule))
            .map(str::to_owned)
            .collect();
        Some(Self { url, bypass })
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn ureq_proxy(&self) -> Result<ureq::Proxy, ProxyUrlError> {
        ureq::Proxy::new(&self.url).map_err(|_| ProxyUrlError::Invalid)
    }

    /// `NO_PROXY` value: loopback always bypasses, followed by configured rules.
    pub fn no_proxy(&self) -> String {
        let mut entries: Vec<String> = LOOPBACK_BYPASS
            .iter()
            .map(|host| (*host).to_owned())
            .collect();
        for rule in &self.bypass {
            if !entries.iter().any(|entry| entry == rule) {
                entries.push(rule.clone());
            }
        }
        entries.join(",")
    }

    /// Proxy environment variables injected into agent child processes.
    pub fn env_pairs(&self) -> Vec<(String, String)> {
        let no_proxy = self.no_proxy();
        let mut pairs = Vec::with_capacity(8);
        for key in [
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "ALL_PROXY",
            "http_proxy",
            "https_proxy",
            "all_proxy",
        ] {
            pairs.push((key.to_owned(), self.url.clone()));
        }
        pairs.push(("NO_PROXY".to_owned(), no_proxy.clone()));
        pairs.push(("no_proxy".to_owned(), no_proxy));
        pairs
    }

    /// Whether `url` should bypass the explicit proxy (loopback or a bypass rule).
    pub fn bypasses_url(&self, url: &str) -> bool {
        let Some(target) = ProxyTarget::parse(url) else {
            return false;
        };
        if is_loopback_host(&target.host) {
            return true;
        }
        self.bypass.iter().any(|rule| target.matches_rule(rule))
    }
}

struct ProxyTarget {
    host: String,
    port: Option<u16>,
}

impl ProxyTarget {
    fn parse(url: &str) -> Option<Self> {
        let trimmed = url.trim();
        let (scheme, rest) = trimmed.split_once("://")?;
        let scheme = scheme.to_ascii_lowercase();
        let authority = rest.split(['/', '?', '#']).next()?;
        let authority = authority
            .rsplit_once('@')
            .map_or(authority, |(_, host)| host);
        let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
            let (host, tail) = rest.split_once(']')?;
            (host, tail.strip_prefix(':'))
        } else if let Some((host, port)) = authority.rsplit_once(':')
            && !host.contains(':')
            && !port.is_empty()
            && port.chars().all(|ch| ch.is_ascii_digit())
        {
            (host, Some(port))
        } else {
            (authority, None)
        };
        let host = normalize_host(host);
        if host.is_empty() {
            return None;
        }
        let port = port
            .and_then(|port| port.parse().ok())
            .or_else(|| default_scheme_port(&scheme));
        Some(Self { host, port })
    }

    fn matches_rule(&self, raw: &str) -> bool {
        let rule = raw.trim().to_ascii_lowercase();
        if rule.is_empty() {
            return false;
        }
        if rule == "*" {
            return true;
        }
        if rule == "<local>" {
            return !self.host.contains('.') && !self.host.contains(':');
        }
        let (rule, scheme_port) = match rule.split_once("://") {
            Some((scheme, rest)) => (rest.to_owned(), default_scheme_port(scheme)),
            None => (rule, None),
        };
        let (rule_host, explicit_port) = split_rule_port(&rule);
        let rule_port = explicit_port.or(scheme_port);
        if let Some(port) = rule_port
            && self.port != Some(port)
        {
            return false;
        }
        if let Some((network, prefix)) = rule_host.split_once('/') {
            let (Some(host), Some(network), Ok(prefix)) = (
                parse_ipv4(&self.host),
                parse_ipv4(network),
                prefix.parse::<u32>(),
            ) else {
                return false;
            };
            if prefix > 32 {
                return false;
            }
            let mask = if prefix == 0 {
                0
            } else {
                u32::MAX << (32 - prefix)
            };
            return host & mask == network & mask;
        }
        if parse_ipv4(&rule_host).is_some() || rule_host.contains(':') {
            return self.host == normalize_host(&rule_host);
        }
        let pattern = if rule_host.starts_with('.') {
            format!("*{rule_host}")
        } else {
            rule_host
        };
        let pattern = normalize_host(&pattern);
        if pattern.contains('*') {
            return glob_match(&self.host, &pattern)
                || pattern
                    .strip_prefix("*.")
                    .is_some_and(|domain| self.host == domain);
        }
        self.host == pattern || self.host.ends_with(&format!(".{pattern}"))
    }
}

fn default_scheme_port(scheme: &str) -> Option<u16> {
    match scheme {
        "http" | "ws" => Some(80),
        "https" | "wss" => Some(443),
        _ => None,
    }
}

fn split_rule_port(rule: &str) -> (String, Option<u16>) {
    if let Some(rest) = rule.strip_prefix('[')
        && let Some((host, tail)) = rest.split_once(']')
    {
        let port = tail.strip_prefix(':').and_then(|port| port.parse().ok());
        return (host.to_owned(), port);
    }
    if let Some((host, port)) = rule.rsplit_once(':')
        && !host.contains(':')
        && !port.is_empty()
        && port.chars().all(|ch| ch.is_ascii_digit())
        && let Ok(port) = port.parse()
    {
        return (host.to_owned(), Some(port));
    }
    (rule.to_owned(), None)
}

fn normalize_host(host: &str) -> String {
    let lower = host.trim().to_ascii_lowercase();
    let lower = lower
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(&lower)
        .to_owned();
    lower.strip_suffix('.').unwrap_or(&lower).to_owned()
}

fn is_loopback_host(host: &str) -> bool {
    let host = normalize_host(host);
    if host == "localhost" || host.ends_with(".localhost") || host == "::1" {
        return true;
    }
    let ipv4 = host.strip_prefix("::ffff:").unwrap_or(&host);
    parse_ipv4(ipv4).is_some_and(|address| address >> 24 == 127)
}

fn parse_ipv4(host: &str) -> Option<u32> {
    let mut parts = host.split('.');
    let mut value = 0u32;
    for _ in 0..4 {
        let part = parts.next()?;
        if part.is_empty() || part.len() > 3 || !part.chars().all(|ch| ch.is_ascii_digit()) {
            return None;
        }
        let octet: u32 = part.parse().ok()?;
        if octet > 255 {
            return None;
        }
        value = (value << 8) | octet;
    }
    if parts.next().is_some() {
        return None;
    }
    Some(value)
}

fn glob_match(host: &str, pattern: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return host == pattern;
    }
    let Some(rest) = host.strip_prefix(parts[0]) else {
        return false;
    };
    let Some(rest) = rest.strip_suffix(parts[parts.len() - 1]) else {
        return false;
    };
    let mut remaining = rest;
    for part in &parts[1..parts.len() - 1] {
        if part.is_empty() {
            continue;
        }
        let Some(index) = remaining.find(part) else {
            return false;
        };
        remaining = &remaining[index + part.len()..];
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_proxy_urls() {
        assert_eq!(normalize_proxy_url(""), Ok(String::new()));
        assert_eq!(normalize_proxy_url("   "), Ok(String::new()));
        assert_eq!(
            normalize_proxy_url(" http://127.0.0.1:7890 "),
            Ok("http://127.0.0.1:7890".to_owned())
        );
        assert_eq!(
            normalize_proxy_url("127.0.0.1:7890"),
            Ok("http://127.0.0.1:7890".to_owned())
        );
        assert_eq!(
            normalize_proxy_url("HTTP://proxy.example.com:8080/path"),
            Ok("http://proxy.example.com:8080".to_owned())
        );
        assert_eq!(
            normalize_proxy_url("socks5://user:pass@127.0.0.1:1080"),
            Ok("socks5://user:pass@127.0.0.1:1080".to_owned())
        );
        assert_eq!(
            normalize_proxy_url("http://[::1]:7890"),
            Ok("http://[::1]:7890".to_owned())
        );
    }

    #[test]
    fn rejects_invalid_proxy_urls() {
        assert_eq!(
            normalize_proxy_url("ftp://127.0.0.1:21"),
            Err(ProxyUrlError::UnsupportedProtocol)
        );
        assert_eq!(
            normalize_proxy_url("http://"),
            Err(ProxyUrlError::MissingHost)
        );
        assert_eq!(
            normalize_proxy_url("http://:7890"),
            Err(ProxyUrlError::MissingHost)
        );
        assert_eq!(
            normalize_proxy_url("http://127.0.0.1:99999"),
            Err(ProxyUrlError::Invalid)
        );
        assert_eq!(
            normalize_proxy_url("http://127.0.0.1:abc"),
            Err(ProxyUrlError::Invalid)
        );
        assert_eq!(
            normalize_proxy_url("http://127.0.0.1 7890"),
            Err(ProxyUrlError::Invalid)
        );
        assert_eq!(
            normalize_proxy_url(&format!("http://{}", "a".repeat(PROXY_URL_MAX_LENGTH))),
            Err(ProxyUrlError::TooLong)
        );
    }

    #[test]
    fn normalizes_bypass_rules_and_builds_env() {
        assert_eq!(
            normalize_bypass_rules(" *.internal, localhost ;corp.local\n*.internal "),
            "*.internal,localhost,corp.local"
        );
        let proxy = ProxyConfig::from_settings("http://127.0.0.1:7890", "*.internal;localhost")
            .expect("proxy config");
        assert_eq!(proxy.url(), "http://127.0.0.1:7890");
        assert_eq!(proxy.no_proxy(), "localhost,127.0.0.1,::1,*.internal");
        let env = proxy.env_pairs();
        assert_eq!(env.len(), 8);
        for key in [
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "ALL_PROXY",
            "http_proxy",
            "https_proxy",
            "all_proxy",
        ] {
            assert_eq!(
                env.iter()
                    .find(|(name, _)| name == key)
                    .map(|(_, value)| value.as_str()),
                Some("http://127.0.0.1:7890")
            );
        }
        for key in ["NO_PROXY", "no_proxy"] {
            assert_eq!(
                env.iter()
                    .find(|(name, _)| name == key)
                    .map(|(_, value)| value.as_str()),
                Some("localhost,127.0.0.1,::1,*.internal")
            );
        }
        assert!(ProxyConfig::from_settings("", "").is_none());
        assert!(ProxyConfig::from_settings("ftp://proxy", "").is_none());
    }

    #[test]
    fn matches_bypass_rules_for_requests() {
        let proxy = ProxyConfig::from_settings(
            "http://127.0.0.1:7890",
            "*.internal;corp.local;10.0.0.0/8;api.example.com:8443;<local>",
        )
        .expect("proxy config");
        for url in [
            "http://localhost:8080/api",
            "https://sub.localhost/api",
            "http://127.0.0.1:9000/api",
            "http://127.8.9.10/api",
            "http://[::1]:8080/api",
            "https://quota.internal/usage",
            "https://internal/usage",
            "https://svc.corp.local/usage",
            "https://corp.local/usage",
            "http://10.2.3.4/usage",
            "https://api.example.com:8443/usage",
            "http://intranet/usage",
        ] {
            assert!(proxy.bypasses_url(url), "expected bypass for {url}");
        }
        for url in [
            "https://chatgpt.com/backend-api/wham/usage",
            "https://notinternal.com/usage",
            "https://api.example.com/usage",
            "http://11.0.0.1/usage",
        ] {
            assert!(!proxy.bypasses_url(url), "expected proxy for {url}");
        }
    }
}
