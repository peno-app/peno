//! Local IPC endpoint, pairing and desktop message contract.

/// Name of the endpoint file inside the daemon state directory.
pub const ENDPOINT_FILE: &str = "endpoint.json";

use std::path::{Path, PathBuf};

use peno_link::Failure;
use peno_protocol::app::View;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Endpoint {
    pub port: u16,
    pub token: String,
    pub pid: u32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    Address,
    Invitation,
    Transport,
    Tls,
    Timeout,
    PeerOffline,
    RateLimited,
    Rejected,
    Protocol,
    Mismatch,
    Cancelled,
}

impl From<Failure> for FailureKind {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Address => Self::Address,
            Failure::Invitation => Self::Invitation,
            Failure::Transport => Self::Transport,
            Failure::Tls => Self::Tls,
            Failure::Timeout => Self::Timeout,
            Failure::PeerOffline => Self::PeerOffline,
            Failure::RateLimited => Self::RateLimited,
            Failure::Rejected => Self::Rejected,
            Failure::Protocol => Self::Protocol,
            Failure::Mismatch => Self::Mismatch,
            Failure::Cancelled => Self::Cancelled,
        }
    }
}

impl From<FailureKind> for Failure {
    fn from(kind: FailureKind) -> Self {
        match kind {
            FailureKind::Address => Failure::Address,
            FailureKind::Invitation => Failure::Invitation,
            FailureKind::Transport => Failure::Transport,
            FailureKind::Tls => Failure::Tls,
            FailureKind::Timeout => Failure::Timeout,
            FailureKind::PeerOffline => Failure::PeerOffline,
            FailureKind::RateLimited => Failure::RateLimited,
            FailureKind::Rejected => Failure::Rejected,
            FailureKind::Protocol => Failure::Protocol,
            FailureKind::Mismatch => Failure::Mismatch,
            FailureKind::Cancelled => Failure::Cancelled,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DeviceState {
    Online,
    #[default]
    Reconnecting,
}

/// Thresholds for escalating a reconnecting device into a visible failure state.
pub const WARNING_ATTEMPTS: u32 = 3;
pub const UNREACHABLE_ATTEMPTS: u32 = 12;
pub const STALE_SINCE_LAST_CONNECT_MS: i64 = 60_000;

/// User-facing connection verdict derived from transport evidence, not just the retry loop.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DevicePhase {
    Connected,
    #[default]
    Connecting,
    Retrying,
    Unreachable,
    AuthFailed,
}

pub fn classify_device_phase(
    state: DeviceState,
    reconnect_attempts: u32,
    last_connected_at_ms: Option<i64>,
    last_failure: Option<FailureKind>,
    now_ms: i64,
) -> DevicePhase {
    match state {
        DeviceState::Online => DevicePhase::Connected,
        DeviceState::Reconnecting => {
            if matches!(
                last_failure,
                Some(
                    FailureKind::Rejected
                        | FailureKind::Mismatch
                        | FailureKind::Protocol
                        | FailureKind::Address
                )
            ) {
                return DevicePhase::AuthFailed;
            }
            if reconnect_attempts >= UNREACHABLE_ATTEMPTS
                && last_connected_at_ms
                    .is_none_or(|ts| now_ms.saturating_sub(ts) >= STALE_SINCE_LAST_CONNECT_MS)
            {
                return DevicePhase::Unreachable;
            }
            if reconnect_attempts >= WARNING_ATTEMPTS {
                DevicePhase::Retrying
            } else {
                DevicePhase::Connecting
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeviceInfo {
    pub link_id: u64,
    pub pairing_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Whether `name` is a phone-set custom name rather than a system default.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub name_custom: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    #[serde(default)]
    pub state: DeviceState,
    #[serde(default)]
    pub phase: DevicePhase,
    #[serde(default)]
    pub reconnect_attempts: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_connected_at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_failure: Option<FailureKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport: Option<String>,
    /// Latest phone-reported application RTT, cleared on disconnect or transport switch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<u32>,
    /// Local receipt time of `latency_ms`, for freshness checks in clients.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latency_at_ms: Option<i64>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum HostStatus {
    Off,
    Connecting,
    Invite,
    Confirmed,
    Online,
    Reconnecting,
    Failed { failure: FailureKind },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum DesktopMessage {
    Hello {
        token: String,
    },
    Begin {
        address: String,
    },
    Confirm,
    Forget,
    ForgetDevice {
        link_id: u64,
    },
    SetAlias {
        link_id: u64,
        alias: Option<String>,
    },
    SetHostName {
        name: Option<String>,
    },
    RetryDevice {
        link_id: u64,
    },
    Reply {
        id: u64,
        view: View,
    },
    Snapshot {
        view: View,
    },
    Subscribe,
    Call {
        id: u64,
        method: String,
        args: Value,
    },
    Environment {
        vars: std::collections::HashMap<String, String>,
    },
    Shutdown,
}

/// Outbound local IPC frame. `S` is the state snapshot type: the daemon uses
/// its typed `StateSnapshot`, while clients can deserialize the same wire shape
/// with `serde_json::Value` and decode snapshots at the store boundary.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    deny_unknown_fields,
    bound(deserialize = "S: serde::Deserialize<'de>")
)]
pub enum ServerMessage<S = Value> {
    Welcome {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        saved_address: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        build: Option<String>,
    },
    Status {
        status: HostStatus,
    },
    Invitation {
        ticket: String,
    },
    Verify {
        code: String,
    },
    Devices {
        devices: Vec<DeviceInfo>,
    },
    AttachmentStart {
        meta: peno_protocol::app::AttachmentMeta,
        total: u32,
    },
    AttachmentChunk {
        id: u64,
        index: u32,
        total: u32,
        data: String,
    },
    Request {
        id: u64,
        command: peno_protocol::app::Command,
    },
    State {
        snapshot: S,
    },
    CallResult {
        id: u64,
        result: Result<Value, String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        snapshot: Option<S>,
    },
}

pub fn state_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("NSH_PENO_DAEMON_DIR")
        && !dir.is_empty()
    {
        return PathBuf::from(dir);
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join("Library/Application Support/peno/daemon");
    }
    #[cfg(target_os = "windows")]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local).join("peno/daemon");
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(state) = std::env::var_os("XDG_STATE_HOME") {
            return PathBuf::from(state).join("peno/daemon");
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(".local/state/peno/daemon");
        }
    }
    std::env::temp_dir().join("peno-daemon")
}

pub fn endpoint_path(dir: &Path) -> PathBuf {
    dir.join(ENDPOINT_FILE)
}

pub fn read_endpoint(dir: &Path) -> Option<Endpoint> {
    let text = std::fs::read_to_string(endpoint_path(dir)).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn write_endpoint(dir: &Path, endpoint: &Endpoint) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(endpoint)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    crate::private_file::write(&endpoint_path(dir), &bytes)
}

pub fn random_token() -> Result<String, String> {
    use base64::Engine;
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| "cannot generate daemon token".to_owned())?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
}

/// Ask a daemon for an explicit state directory to shut down (tests/tools).
pub fn shutdown_blocking(dir: &Path) {
    use std::io::Write as _;
    let Some(endpoint) = read_endpoint(dir) else {
        return;
    };
    if let Ok(mut stream) = std::net::TcpStream::connect(("127.0.0.1", endpoint.port)) {
        let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(500)));
        let _ = stream.set_write_timeout(Some(std::time::Duration::from_millis(500)));
        let mut hello = serde_json::to_vec(&DesktopMessage::Hello {
            token: endpoint.token.clone(),
        })
        .unwrap_or_default();
        hello.push(b'\n');
        if stream.write_all(&hello).is_err() || stream.flush().is_err() {
            return;
        }
        let mut shut = serde_json::to_vec(&DesktopMessage::Shutdown).unwrap_or_default();
        shut.push(b'\n');
        let _ = stream.write_all(&shut);
        let _ = stream.flush();
        use std::io::Read;
        let mut sink = [0u8; 64];
        let _ = stream.read(&mut sink);
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while std::time::Instant::now() < deadline {
        if !endpoint_path(dir).exists() {
            return;
        }
        if std::net::TcpStream::connect(("127.0.0.1", endpoint.port)).is_err() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_rotation_ignores_stale_predictable_temp_files() {
        let dir = tempfile::tempdir().unwrap();
        let stale = dir.path().join("endpoint.json.tmp");
        std::fs::write(&stale, b"unrelated").unwrap();
        for token in ["first", "second"] {
            write_endpoint(
                dir.path(),
                &Endpoint {
                    port: 10001,
                    token: token.into(),
                    pid: 42,
                },
            )
            .unwrap();
            assert_eq!(read_endpoint(dir.path()).unwrap().token, token);
        }
        assert_eq!(std::fs::read(stale).unwrap(), b"unrelated");
    }

    #[test]
    fn random_token_is_url_safe_entropy() {
        let first = random_token().unwrap();
        let second = random_token().unwrap();
        assert_ne!(first, second);
        assert!(first.len() >= 40);
        assert!(
            first
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        );
    }

    #[test]
    fn endpoint_wire_shape_is_stable() {
        let endpoint = Endpoint {
            port: 43210,
            token: "secret".to_owned(),
            pid: 1234,
        };
        let value = serde_json::to_value(&endpoint).unwrap();
        assert_eq!(
            value,
            serde_json::json!({ "port": 43210, "token": "secret", "pid": 1234 })
        );
        assert_eq!(serde_json::from_value::<Endpoint>(value).unwrap(), endpoint);
    }

    #[test]
    fn desktop_message_wire_shape_is_stable() {
        let message = DesktopMessage::Call {
            id: 7,
            method: "snapshot".to_owned(),
            args: Value::Null,
        };
        let value = serde_json::to_value(&message).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "type": "call",
                "id": 7,
                "method": "snapshot",
                "args": null
            })
        );
        assert_eq!(
            serde_json::from_value::<DesktopMessage>(value).unwrap(),
            message
        );
    }

    #[test]
    fn server_message_wire_frames_keep_snapshot_json() {
        let snapshot = serde_json::json!({"theme": "system", "lan_access": true});
        let state = ServerMessage::State {
            snapshot: snapshot.clone(),
        };
        let line = serde_json::to_string(&state).unwrap();
        assert_eq!(
            line,
            r#"{"type":"state","snapshot":{"lan_access":true,"theme":"system"}}"#
        );
        let decoded: ServerMessage = serde_json::from_str(&line).unwrap();
        assert_eq!(decoded, state);

        let call = ServerMessage::CallResult {
            id: 7,
            result: Ok(Value::Bool(true)),
            snapshot: Some(snapshot),
        };
        let line = serde_json::to_string(&call).unwrap();
        assert_eq!(serde_json::from_str::<ServerMessage>(&line).unwrap(), call);

        let welcome = ServerMessage::Welcome {
            saved_address: None,
            build: Some("build-id".to_owned()),
        };
        let line = serde_json::to_string(&welcome).unwrap();
        assert_eq!(line, r#"{"type":"welcome","build":"build-id"}"#);
        assert_eq!(
            serde_json::from_str::<ServerMessage>(&line).unwrap(),
            welcome
        );
    }

    #[test]
    fn device_phase_escalates_with_retries_and_failures() {
        assert_eq!(
            classify_device_phase(DeviceState::Online, 0, None, None, 1000),
            DevicePhase::Connected
        );
        assert_eq!(
            classify_device_phase(DeviceState::Reconnecting, 0, None, None, 1000),
            DevicePhase::Connecting
        );
        assert_eq!(
            classify_device_phase(
                DeviceState::Reconnecting,
                WARNING_ATTEMPTS,
                None,
                None,
                1000
            ),
            DevicePhase::Retrying
        );
        assert_eq!(
            classify_device_phase(
                DeviceState::Reconnecting,
                UNREACHABLE_ATTEMPTS,
                None,
                None,
                STALE_SINCE_LAST_CONNECT_MS + 1000
            ),
            DevicePhase::Unreachable
        );
        assert_eq!(
            classify_device_phase(
                DeviceState::Reconnecting,
                0,
                None,
                Some(FailureKind::Rejected),
                1000
            ),
            DevicePhase::AuthFailed
        );
    }
}
