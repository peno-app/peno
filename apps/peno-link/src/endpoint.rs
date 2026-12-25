//! Relay and LAN endpoint policy for Link v2.

use std::net::IpAddr;

use peno_protocol::link::{self, InviteError};

/// Hosted official relay, built in as the default for desktop and phone clients.
pub const OFFICIAL_URL: &str = "wss://agent-relay.isaced.com/v2/ws";
/// Loopback relay for simulators and local development scripts.
pub const LOCAL_URL: &str = if cfg!(target_os = "android") {
    "ws://10.0.2.2:8080/v2/ws"
} else {
    "ws://127.0.0.1:8080/v2/ws"
};
pub const DIRECT_PORT: u16 = 6769;
pub const RELAY_PATH: &str = "/v2/ws";
pub const DIRECT_PATH: &str = "/v2/link";

/// Resolve the relay URL from `NSH_RELAY_URL`, falling back to the official relay.
pub fn default_relay_url() -> String {
    resolve_relay_url(std::env::var("NSH_RELAY_URL").ok().as_deref())
}

pub fn resolve_relay_url(configured: Option<&str>) -> String {
    configured
        .and_then(|value| normalize_relay(value).ok())
        .unwrap_or_else(|| OFFICIAL_URL.to_owned())
}

pub fn normalize_relay(input: &str) -> Result<String, InviteError> {
    link::relay_endpoint(input)
}

pub fn normalize_direct(input: &str) -> Result<String, InviteError> {
    link::direct_endpoint(input)
}

pub fn peer_allowed(ip: IpAddr) -> bool {
    link::is_private_address(ip)
}

/// Build a validated direct endpoint for a private address.
pub fn direct_url(ip: IpAddr, port: u16) -> Result<String, InviteError> {
    let host = match ip {
        IpAddr::V4(ip) => ip.to_string(),
        IpAddr::V6(ip) => format!("[{ip}]"),
    };
    normalize_direct(&format!("ws://{host}:{port}{DIRECT_PATH}"))
}

/// Direct endpoints advertised by this host's private interfaces.
/// Loopback is included only when no private LAN address is available.
pub fn local_direct_urls(port: u16) -> Vec<String> {
    if port == 0 {
        return Vec::new();
    }
    let mut v4 = std::collections::BTreeSet::new();
    let mut v6 = std::collections::BTreeSet::new();
    if let Ok(interfaces) = if_addrs::get_if_addrs() {
        for interface in interfaces {
            if interface.is_loopback() {
                continue;
            }
            let ip = interface.ip();
            if !peer_allowed(ip) {
                continue;
            }
            match ip {
                IpAddr::V4(ip) if ip.is_link_local() => continue,
                IpAddr::V4(ip) => {
                    v4.insert(ip);
                }
                IpAddr::V6(ip) if ip.is_unicast_link_local() => continue,
                IpAddr::V6(ip) => {
                    v6.insert(ip);
                }
            }
        }
    }
    let mut urls: Vec<String> = v4
        .into_iter()
        .map(IpAddr::V4)
        .chain(v6.into_iter().map(IpAddr::V6))
        .filter_map(|ip| direct_url(ip, port).ok())
        .collect();
    if urls.is_empty()
        && let Ok(local) = direct_url(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), port)
    {
        urls.push(local);
    }
    urls
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_endpoints_require_v2_path_and_secure_remote_plaintext() {
        for valid in [
            OFFICIAL_URL,
            LOCAL_URL,
            "ws://[::1]:8080/v2/ws",
            "ws://10.0.2.2:8080/v2/ws",
        ] {
            assert_eq!(normalize_relay(valid).unwrap(), valid);
        }
        assert_eq!(
            normalize_relay(" wss://relay.example.com ").unwrap(),
            "wss://relay.example.com/v2/ws"
        );
        for invalid in [
            "",
            "ws://relay.example.com",
            "ws://relay.example.com/v2/ws",
            "wss://relay.example.com/v1/ws",
            "http://localhost",
            "wss://user:secret@host",
            "wss://host/?token=test",
            "wss://host/#test",
            "wss://host/healthz",
        ] {
            assert_eq!(normalize_relay(invalid), Err(InviteError::Address));
        }
    }

    #[test]
    fn relay_override_is_validated_before_use() {
        assert_eq!(resolve_relay_url(None), OFFICIAL_URL);
        assert_eq!(
            resolve_relay_url(Some("wss://relay.example.com")),
            "wss://relay.example.com/v2/ws"
        );
        assert_eq!(
            resolve_relay_url(Some("ws://relay.example.com")),
            OFFICIAL_URL
        );
        if std::env::var_os("NSH_RELAY_URL").is_none() {
            assert_eq!(default_relay_url(), OFFICIAL_URL);
        }
    }

    #[test]
    fn direct_endpoints_accept_only_private_networks() {
        for valid in [
            "ws://127.0.0.1:6769/v2/link",
            "ws://10.0.0.5:6769/v2/link",
            "ws://172.16.4.2:6769/v2/link",
            "ws://192.168.1.20:6769",
            "ws://169.254.3.4:6769/v2/link",
            "ws://100.64.0.1:6769/v2/link",
            "ws://[::1]:6769/v2/link",
            "ws://[fd00::20]:6769/v2/link",
            "ws://[fe80::1]:6769/v2/link",
            "ws://localhost:6769/v2/link",
            "ws://studio.local:6769/v2/link",
        ] {
            let normalized = normalize_direct(valid).unwrap();
            assert!(normalized.ends_with("/v2/link"), "{normalized}");
        }
        for invalid in [
            "ws://8.8.8.8:6769/v2/link",
            "ws://relay.example.com:6769/v2/link",
            "ws://100.128.0.1:6769/v2/link",
            "ws://[2001:db8::1]:6769/v2/link",
            "wss://192.168.1.20:6769/v2/link",
            "ws://192.168.1.20:6769/other",
            "ws://user:secret@192.168.1.20:6769/v2/link",
            "ws://192.168.1.20:6769/v2/link?x=1",
            "ws://192.168.1.20:6769/v2/link#frag",
        ] {
            assert_eq!(normalize_direct(invalid), Err(InviteError::Address));
        }
    }

    #[test]
    fn direct_url_formats_ipv4_and_ipv6_candidates() {
        assert_eq!(
            direct_url("192.168.1.20".parse().unwrap(), DIRECT_PORT).unwrap(),
            "ws://192.168.1.20:6769/v2/link"
        );
        assert_eq!(
            direct_url("fd00::20".parse().unwrap(), DIRECT_PORT).unwrap(),
            "ws://[fd00::20]:6769/v2/link"
        );
        assert_eq!(
            direct_url("8.8.8.8".parse().unwrap(), DIRECT_PORT),
            Err(InviteError::Address)
        );
        assert_eq!(
            direct_url("127.0.0.1".parse().unwrap(), 0),
            Err(InviteError::Address)
        );
    }

    #[test]
    fn peer_filter_matches_private_address_policy() {
        for allowed in [
            "127.0.0.1",
            "10.1.2.3",
            "172.31.0.1",
            "192.168.1.1",
            "169.254.2.2",
            "100.64.0.1",
            "::1",
            "fd12::1",
            "fe80::1",
        ] {
            assert!(peer_allowed(allowed.parse().unwrap()), "{allowed}");
        }
        for denied in ["8.8.8.8", "172.32.0.1", "100.128.0.1", "2001:db8::1"] {
            assert!(!peer_allowed(denied.parse().unwrap()), "{denied}");
        }
    }
}
