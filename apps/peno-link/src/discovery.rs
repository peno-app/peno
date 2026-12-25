//! Private-LAN discovery via mDNS (`_peno._tcp`). Discovery only supplies
//! dial candidates; Noise mutual authentication still verifies the host.

use std::time::Duration;

use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use peno_protocol::link::Transport;
use tokio::time::{Instant, timeout};

use crate::{Failure, endpoint};

pub const SERVICE_TYPE: &str = "_peno._tcp.local.";

pub struct Advertisement {
    daemon: ServiceDaemon,
    fullname: String,
}

impl Advertisement {
    pub fn start(host_id: &str, port: u16, name: &str) -> Result<Self, Failure> {
        let daemon = ServiceDaemon::new().map_err(|_| Failure::Transport)?;
        let instance = format!("Peno {}", short_id(host_id));
        let host_name = format!("peno-{}.local.", host_key(host_id));
        let ips = endpoint::local_direct_urls(port)
            .into_iter()
            .filter_map(|url| {
                let without = url
                    .strip_prefix("ws://")?
                    .strip_suffix(endpoint::DIRECT_PATH)?;
                let host = without.rsplit_once(':')?.0;
                Some(host.trim_matches(['[', ']']).to_owned())
            })
            .collect::<Vec<_>>();
        let ips = if ips.is_empty() {
            "127.0.0.1".to_owned()
        } else {
            ips.join(",")
        };
        let port_text = port.to_string();
        let properties = [
            ("host_id", host_id),
            ("port", port_text.as_str()),
            ("v", "2"),
            ("name", name),
        ];
        let info = ServiceInfo::new(
            SERVICE_TYPE,
            &instance,
            &host_name,
            ips,
            port,
            &properties[..],
        )
        .map_err(|_| Failure::Protocol)?;
        let fullname = info.get_fullname().to_owned();
        daemon.register(info).map_err(|_| Failure::Transport)?;
        Ok(Self { daemon, fullname })
    }
}

impl Drop for Advertisement {
    fn drop(&mut self) {
        let _ = self.daemon.unregister(&self.fullname);
        let _ = self.daemon.shutdown();
    }
}

/// Browse for a host id for at most `wait` and return validated direct URLs.
pub async fn discover_urls(host_id: &str, wait: Duration) -> Vec<String> {
    if !peno_protocol::link::valid_id(host_id) || wait.is_zero() {
        return Vec::new();
    }
    let Ok(daemon) = ServiceDaemon::new() else {
        return Vec::new();
    };
    let Ok(receiver) = daemon.browse(SERVICE_TYPE) else {
        let _ = daemon.shutdown();
        return Vec::new();
    };
    let deadline = Instant::now() + wait;
    let mut urls = Vec::new();
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        let event = match timeout(remaining, receiver.recv_async()).await {
            Ok(Ok(event)) => event,
            _ => break,
        };
        let ServiceEvent::ServiceResolved(service) = event else {
            continue;
        };
        if service.get_property_val_str("host_id") != Some(host_id)
            || service.get_property_val_str("v") != Some("2")
            || service.get_port() == 0
        {
            continue;
        }
        let port = service.get_port();
        let mut found = service
            .get_addresses()
            .iter()
            .filter_map(|address| {
                let ip = address.to_ip_addr();
                endpoint::peer_allowed(ip)
                    .then(|| endpoint::direct_url(ip, port).ok())
                    .flatten()
            })
            .collect::<Vec<_>>();
        if !found.is_empty() {
            found.sort();
            found.dedup();
            urls = found;
            break;
        }
    }
    let _ = daemon.shutdown();
    urls
}

fn short_id(host_id: &str) -> String {
    host_id.chars().take(8).collect()
}

fn host_key(host_id: &str) -> String {
    let mut key: String = host_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    key.truncate(32);
    if key.is_empty() {
        key.push_str("host");
    }
    key
}

/// Event name helper used by daemon logging without exposing pairing data.
pub fn transport_name(transport: Transport) -> &'static str {
    match transport {
        Transport::Relay => "relay",
        Transport::Direct => "direct",
    }
}
