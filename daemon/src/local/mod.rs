//! Local IPC between the desktop UI and the background daemon.
//!
//! The daemon listens on a loopback TCP port; the endpoint file (mode 0600)
//! carries the port and a per-launch bearer token. Each line is one JSON frame.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::state::snapshot::StateSnapshot;
use peno_link::Failure;
use peno_protocol::app::{Command as SessionCommand, View};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::oneshot;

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

/// Fingerprint of the daemon source shared with desktop builds; used to spot
/// a stale daemon process during the local IPC handshake.
pub const BUILD_ID: &str = env!("PENO_DAEMON_BUILD_ID");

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

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ServerMessage {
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
        command: SessionCommand,
    },
    State {
        snapshot: StateSnapshot,
    },
    CallResult {
        id: u64,
        result: Result<Value, String>,
        /// Omitted when the daemon knows this connection already has the exact
        /// same snapshot (repeated no-op/read-only calls).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        snapshot: Option<StateSnapshot>,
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
    dir.join(crate::state::ENDPOINT_FILE)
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

pub fn has_saved_link() -> bool {
    crate::state::has_saved_link(&state_dir())
}

/// Ask a daemon for an explicit state directory to shut down (tests/tools).
pub fn shutdown_blocking(dir: &Path) {
    use std::io::Write as _;
    let Some(endpoint) = read_endpoint(dir) else {
        return;
    };
    if let Ok(mut stream) = std::net::TcpStream::connect(("127.0.0.1", endpoint.port)) {
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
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
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if !endpoint_path(dir).exists() {
            return;
        }
        if std::net::TcpStream::connect(("127.0.0.1", endpoint.port)).is_err() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

async fn connect_endpoint(dir: &Path) -> Option<(TcpStream, String)> {
    let endpoint = read_endpoint(dir)?;
    let connection = tokio::time::timeout(
        Duration::from_millis(500),
        TcpStream::connect(("127.0.0.1", endpoint.port)),
    )
    .await
    .ok()?
    .ok()?;
    Some((connection, endpoint.token))
}

pub async fn send_line<W: AsyncWriteExt + Unpin, T: Serialize>(
    writer: &mut W,
    message: &T,
) -> std::io::Result<()> {
    let mut bytes = serde_json::to_vec(message)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    bytes.push(b'\n');
    writer.write_all(&bytes).await?;
    writer.flush().await
}

pub const MAX_IPC_LINE_BYTES: usize = 16 * 1024 * 1024;

/// Read one newline-delimited line with a hard byte cap so a client cannot OOM
/// the daemon before authentication or later. Rejects oversized lines with an
/// `InvalidData` error instead of buffering them unboundedly.
pub async fn read_bounded_line<R: tokio::io::AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
    max_bytes: usize,
) -> std::io::Result<Option<String>> {
    let mut bytes: Vec<u8> = Vec::new();
    loop {
        let buf = reader.fill_buf().await?;
        if buf.is_empty() {
            break;
        }
        let newline_pos = buf.iter().position(|&b| b == b'\n');
        let content_len = newline_pos.unwrap_or(buf.len());
        if bytes.len().saturating_add(content_len) > max_bytes {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("IPC line exceeds {max_bytes} byte limit"),
            ));
        }
        let consume_len = newline_pos.map_or(buf.len(), |pos| pos + 1);
        bytes.extend_from_slice(&buf[..consume_len]);
        reader.consume(consume_len);
        if newline_pos.is_some() {
            break;
        }
    }
    if bytes.is_empty() {
        return Ok(None);
    }
    while matches!(bytes.last(), Some(b'\n' | b'\r')) {
        bytes.pop();
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

pub async fn read_line<R: tokio::io::AsyncRead + Unpin, T: for<'de> Deserialize<'de>>(
    reader: &mut BufReader<R>,
) -> std::io::Result<Option<T>> {
    let mut line = String::new();
    if reader.read_line(&mut line).await? == 0 {
        return Ok(None);
    }
    serde_json::from_str(&line)
        .map(Some)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

/// Connect to a running daemon, or spawn `peno-daemon` for this state directory.
pub async fn connect_or_spawn() -> Result<(TcpStream, String), String> {
    connect_or_spawn_in(state_dir()).await
}

/// Connect to a daemon for an explicit state directory, spawning it when needed.
pub async fn connect_or_spawn_in(dir: PathBuf) -> Result<(TcpStream, String), String> {
    if let Some(found) = connect_endpoint(&dir).await {
        return Ok(found);
    }
    let mut child = spawn_daemon_process(&dir)?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut exited = false;
    loop {
        if let Some(found) = connect_endpoint(&dir).await {
            return Ok(found);
        }
        if !exited && let Ok(Some(_)) = child.try_wait() {
            exited = true;
        }
        if Instant::now() >= deadline {
            return Err(if exited {
                "peno-daemon exited during startup".to_owned()
            } else {
                "peno-daemon did not start in time".to_owned()
            });
        }
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
}

fn spawn_daemon_process(dir: &Path) -> Result<std::process::Child, String> {
    let binary = daemon_binary().ok_or_else(|| "peno-daemon binary not found".to_owned())?;
    let mut command = Command::new(&binary);
    command.arg("--dir").arg(dir);
    command.env("NSH_PENO_DAEMON_DIR", dir);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        // The daemon outlives the desktop; never put it in an installer job.
        use std::os::windows::process::CommandExt;
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    command
        .spawn()
        .map_err(|error| format!("cannot start {}: {error}", binary.display()))
}

/// Synchronous variant used by the desktop UI during startup and for RPC.
pub fn connect_or_spawn_blocking(dir: &Path) -> Result<(std::net::TcpStream, String), String> {
    if let Some(found) = connect_endpoint_blocking(dir) {
        return Ok(found);
    }
    let mut child = spawn_daemon_process(dir)?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut exited = false;
    loop {
        if let Some(found) = connect_endpoint_blocking(dir) {
            return Ok(found);
        }
        if !exited && let Ok(Some(_)) = child.try_wait() {
            exited = true;
        }
        if Instant::now() >= deadline {
            return Err(if exited {
                "peno-daemon exited during startup".to_owned()
            } else {
                "peno-daemon did not start in time".to_owned()
            });
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

fn connect_endpoint_blocking(dir: &Path) -> Option<(std::net::TcpStream, String)> {
    let endpoint = read_endpoint(dir)?;
    let stream = std::net::TcpStream::connect(("127.0.0.1", endpoint.port)).ok()?;
    let timeout = Some(Duration::from_secs(2));
    let _ = stream.set_read_timeout(timeout);
    let _ = stream.set_write_timeout(timeout);
    Some((stream, endpoint.token))
}

fn daemon_binary() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("NSH_DAEMON_BIN") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for name in ["peno-daemon", "peno-daemon.exe"] {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    #[cfg(debug_assertions)]
    {
        // Cargo integration tests live under target/*/deps and must use the
        // in-process daemon fallback instead of leaking a detached daemon per test.
        let under_test_runner = std::env::current_exe().ok().is_some_and(|exe| {
            exe.parent()
                .and_then(Path::file_name)
                .is_some_and(|name| name == "deps")
        });
        if !under_test_runner {
            let dev = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("target/debug")
                .join(format!("peno-daemon{}", std::env::consts::EXE_SUFFIX));
            if dev.is_file() {
                return Some(dev);
            }
        }
    }
    None
}

pub struct Background {
    shutdown: Option<oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Background {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Starts a daemon server on its own runtime thread (tests and embedded tools).
pub fn spawn_background(dir: PathBuf) -> Result<Background, String> {
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let (shutdown_tx, shutdown_rx) = oneshot::channel();
    let thread_dir = dir.clone();
    let thread = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("daemon test runtime");
        let _ = ready_tx.send(());
        let _ = runtime.block_on(crate::server::serve_until(thread_dir, async move {
            let _ = shutdown_rx.await;
        }));
    });
    let _ = ready_rx.recv();
    let deadline = Instant::now() + Duration::from_secs(3);
    while !endpoint_path(&dir).is_file() {
        if Instant::now() >= deadline {
            return Err("daemon test server did not write its endpoint".to_owned());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(Background {
        shutdown: Some(shutdown_tx),
        thread: Some(thread),
    })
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
    fn classify_escalates_with_attempts_and_staleness() {
        let now = 1_700_000_000_000;
        assert_eq!(
            classify_device_phase(
                DeviceState::Online,
                99,
                None,
                Some(FailureKind::Rejected),
                now
            ),
            DevicePhase::Connected
        );
        assert_eq!(
            classify_device_phase(DeviceState::Reconnecting, 2, Some(now), None, now),
            DevicePhase::Connecting
        );
        assert_eq!(
            classify_device_phase(DeviceState::Reconnecting, 3, Some(now), None, now),
            DevicePhase::Retrying
        );
        assert_eq!(
            classify_device_phase(DeviceState::Reconnecting, 12, Some(now), None, now),
            DevicePhase::Retrying
        );
        assert_eq!(
            classify_device_phase(
                DeviceState::Reconnecting,
                12,
                Some(now - STALE_SINCE_LAST_CONNECT_MS),
                None,
                now
            ),
            DevicePhase::Unreachable
        );
        assert_eq!(
            classify_device_phase(DeviceState::Reconnecting, 12, None, None, now),
            DevicePhase::Unreachable
        );
        assert_eq!(
            classify_device_phase(
                DeviceState::Reconnecting,
                0,
                Some(now),
                Some(FailureKind::Rejected),
                now
            ),
            DevicePhase::AuthFailed
        );
    }

    #[test]
    fn device_info_accepts_legacy_frames() {
        let legacy = r#"{"link_id":1,"pairing_id":"p1","name":"Phone One","state":"online"}"#;
        let info: DeviceInfo = serde_json::from_str(legacy).unwrap();
        assert_eq!(info.state, DeviceState::Online);
        assert_eq!(info.phase, DevicePhase::Connecting);
        assert_eq!(info.reconnect_attempts, 0);
        assert!(info.alias.is_none());
        assert!(info.model.is_none());
        assert!(info.os.is_none());
        assert!(info.os_version.is_none());
        assert!(info.last_connected_at_ms.is_none());
        assert!(info.latency_ms.is_none());
        assert!(info.latency_at_ms.is_none());
    }

    #[tokio::test]
    async fn read_bounded_line_enforces_cap_and_parses_lines() {
        let raw = b"first\r\nsecond\n";
        let mut reader = BufReader::new(&raw[..]);
        assert_eq!(
            read_bounded_line(&mut reader, 32).await.unwrap(),
            Some("first".to_owned())
        );
        assert_eq!(
            read_bounded_line(&mut reader, 32).await.unwrap(),
            Some("second".to_owned())
        );
        assert_eq!(read_bounded_line(&mut reader, 32).await.unwrap(), None);

        let mut oversized = BufReader::new(&b"1234567890abcdef\nshort\n"[..]);
        let err = read_bounded_line(&mut oversized, 8).await.unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);

        // Boundary exact-length line without newline at EOF still succeeds.
        let exact = b"12345678";
        let mut exact_reader = BufReader::new(&exact[..]);
        assert_eq!(
            read_bounded_line(&mut exact_reader, 8).await.unwrap(),
            Some("12345678".to_owned())
        );
    }
}
