//! Phone pairing: the desktop's view of the daemon's relay host, pairing and
//! connected devices, over local IPC. The page is TSX.

use crate::host_info::HostInfo;
use crate::i18n::{tr, tr_ago, tr_count};
use crate::state::{MobileSettingsFile, RelayLine, RelaySelection, RouteInputError, Store};
use nsh_core::prelude::*;
use peno_daemon_api::local::ServerMessage;
use peno_daemon_api::local::{DesktopMessage, DeviceInfo, DevicePhase, DeviceState, HostStatus};
use peno_daemon_api::transport::{connect_or_spawn_in, send_line};
use peno_link::Failure;
use std::path::PathBuf;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::tcp::OwnedWriteHalf;
use tokio::sync::mpsc;

mod bridge;
mod device;
mod qr;

pub(crate) use device::*;
pub(crate) use qr::markup as qr_markup;

#[derive(Clone, PartialEq)]
pub(crate) enum Phase {
    Off,
    Connecting,
    Invite,
    Copied,
    CopyFailed,
    Verify(String),
    Confirmed,
    Failed(Failure),
}

enum BridgeCommand {
    Begin { address: String },
    Confirm,
    Forget,
    ForgetDevice { link_id: u64 },
    SetAlias { link_id: u64, alias: Option<String> },
    SetHostName { name: Option<String> },
    RetryDevice { link_id: u64 },
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

#[derive(Clone, Copy)]
pub(crate) struct Share {
    owner: Owner,
    pub(crate) phase: Signal<Phase>,
    pub(crate) relay_lines: Signal<Vec<RelayLine>>,
    pub(crate) selected_relay: Signal<RelaySelection>,
    pub(crate) device_name: Signal<Option<String>>,
    pub(crate) host_info: Signal<HostInfo>,
    settings_dir: Stored<PathBuf>,
    pub(crate) devices: Signal<Vec<DeviceInfo>>,
    pub(crate) now_ms: Signal<i64>,
    pub(crate) ticket: Stored<String>,
    pub(crate) invitation_received: Signal<Option<std::time::Instant>>,
    bridge: Stored<Option<mpsc::UnboundedSender<BridgeCommand>>>,
    started: Stored<bool>,
    ticker_started: Stored<bool>,
}

impl Share {
    /// Runs `work` under the pairing state's owner, which outlives the page.
    pub(crate) fn run<T>(self, work: impl FnOnce() -> T) -> T {
        self.owner.run(work)
    }
}

#[cfg(test)]
mod tests;
