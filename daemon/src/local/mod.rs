//! Local IPC between the desktop UI and the background daemon.
//!
//! The daemon listens on a loopback TCP port; the endpoint file (mode 0600)
//! carries the port and a per-launch bearer token. Each line is one JSON frame.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use tokio::sync::oneshot;

use crate::state::snapshot::StateSnapshot;

pub use peno_daemon_api::local::ServerMessage as ServerMessageFrame;
pub use peno_daemon_api::local::{
    DesktopMessage, DeviceInfo, DevicePhase, DeviceState, ENDPOINT_FILE, Endpoint, FailureKind,
    HostStatus, STALE_SINCE_LAST_CONNECT_MS, UNREACHABLE_ATTEMPTS, WARNING_ATTEMPTS,
    classify_device_phase, endpoint_path, random_token, read_endpoint, shutdown_blocking,
    state_dir, write_endpoint,
};
pub use peno_daemon_api::transport::{
    BUILD_ID, MAX_IPC_LINE_BYTES, connect_or_spawn, connect_or_spawn_blocking, connect_or_spawn_in,
    read_bounded_line, read_line, send_line,
};

/// The daemon's typed outbound frame; its wire shape is `ServerMessageFrame<Value>`.
pub type ServerMessage = ServerMessageFrame<StateSnapshot>;

pub fn has_saved_link() -> bool {
    crate::state::has_saved_link(&state_dir())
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

    #[test]
    fn typed_server_message_matches_client_value_frame() {
        let snapshot = crate::state::snapshot::StateSnapshot {
            workspaces: Vec::new(),
            active_workspace: None,
            sessions: Vec::new(),
            agents: Vec::new(),
            default_agent: None,
            default_models: Vec::new(),
            default_permission_modes: Vec::new(),
            remember_last_used: true,
            agent_launch: Vec::new(),
            agent_models: Vec::new(),
            automations: Vec::new(),
            automation_runs: Vec::new(),
            bots: Vec::new(),
            theme: "system".to_owned(),
            language: "auto".to_owned(),
            auto_title_summary: false,
            prevent_sleep: false,
            lan_access: false,
            http_proxy: String::new(),
            http_proxy_bypass: String::new(),
            quotas: Vec::new(),
            quota_refreshing: false,
            quota_enabled_providers: Vec::new(),
            persist_error: None,
            sidebar_width: 260.,
            follow_up_behavior: crate::state::FollowUpBehavior::Queue,
        };
        let typed = ServerMessage::State {
            snapshot: snapshot.clone(),
        };
        let client: ServerMessageFrame<serde_json::Value> =
            serde_json::from_str(&serde_json::to_string(&typed).unwrap()).unwrap();
        assert_eq!(
            client,
            ServerMessageFrame::State {
                snapshot: serde_json::to_value(&snapshot).unwrap(),
            }
        );
    }
}
