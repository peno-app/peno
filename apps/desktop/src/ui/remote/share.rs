//! Mobile sharing UI. The daemon owns the relay host, pairing and session
//! dispatch; this window connects over local IPC for pairing controls and
//! status updates.

use super::{
    CARD_RADIUS, PENCIL_ICON, PHONE_ICON, action_button, control_icon, palette, qr, section_title,
    settings_input,
};
use crate::host_info::HostInfo;
use crate::i18n::{tr, tr_ago, tr_count};
use crate::state::{MobileSettingsFile, RelayLine, RelaySelection, RouteInputError, Store};
use crate::ui::controls::{Button, ButtonTone, CHECK_ICON, ControlSize, IconButton};
use nsh_base::theme;
use nsh_core::prelude::*;
use peno_daemon::local::{
    DesktopMessage, DeviceInfo, DevicePhase, DeviceState, HostStatus, ServerMessage,
    connect_or_spawn_in, send_line,
};
use peno_link::Failure;
use std::path::PathBuf;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::tcp::OwnedWriteHalf;
use tokio::sync::mpsc;

#[derive(Clone, PartialEq)]
enum Phase {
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
    RetryDevice { link_id: u64 },
}

async fn send_desktop(writer: &mut OwnedWriteHalf, message: DesktopMessage) -> std::io::Result<()> {
    send_line(writer, &message).await
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

fn is_generic_phone_name(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "手机"
            | "phone"
            | "iphone"
            | "ipad"
            | "ipod"
            | "android"
            | "mobile"
            | "mobile device"
            | "unknown"
    )
}

fn phone_display_name(device: &DeviceInfo, index: usize) -> String {
    if let Some(alias) = device
        .alias
        .as_deref()
        .filter(|alias| !alias.trim().is_empty())
    {
        return alias.trim().to_owned();
    }
    if let Some(name) = device
        .name
        .as_deref()
        .filter(|name| !is_generic_phone_name(name))
    {
        return name.trim().to_owned();
    }
    if let Some(model) = device
        .model
        .as_deref()
        .filter(|model| !model.trim().is_empty())
    {
        return model.trim().to_owned();
    }
    if let Some(name) = device
        .name
        .as_deref()
        .filter(|name| !name.trim().is_empty())
    {
        return name.trim().to_owned();
    }
    if crate::i18n::chinese() {
        format!("手机 {}", index + 1)
    } else {
        format!("Phone {}", index + 1)
    }
}

fn relative_last_seen(last_connected_at_ms: Option<i64>, now_ms: i64) -> Option<String> {
    let ts = last_connected_at_ms?;
    let elapsed = now_ms.saturating_sub(ts).max(0);
    if elapsed < 60_000 {
        Some(tr("Just now", "刚刚"))
    } else if elapsed < 3_600_000 {
        Some(tr_ago("m", "分钟", (elapsed / 60_000) as u64))
    } else if elapsed < 86_400_000 {
        Some(tr_ago("h", "小时", (elapsed / 3_600_000) as u64))
    } else {
        Some(tr_ago("d", "天", (elapsed / 86_400_000) as u64))
    }
}

fn device_phase(device: &DeviceInfo) -> DevicePhase {
    if device.state == DeviceState::Online {
        DevicePhase::Connected
    } else {
        device.phase
    }
}

fn device_status_text(device: &DeviceInfo, now_ms: i64) -> String {
    match device_phase(device) {
        DevicePhase::Connected => tr("Connected", "已连接"),
        DevicePhase::Connecting => tr("Connecting…", "正在连接…"),
        DevicePhase::Retrying => {
            let attempts = device.reconnect_attempts.max(1);
            if crate::i18n::chinese() {
                format!("连接不稳定 · 第 {attempts} 次重试")
            } else {
                format!("Reconnecting · attempt {attempts}")
            }
        }
        DevicePhase::Unreachable => {
            let label = if device.transport.as_deref() == Some("direct") {
                tr("Offline · same Wi-Fi only", "离线 · 仅同一 Wi-Fi 可用")
            } else {
                tr("Unreachable", "无法连接")
            };
            match relative_last_seen(device.last_connected_at_ms, now_ms) {
                Some(seen) => format!("{} · {} {}", label, tr("Last online", "上次在线"), seen),
                None => label,
            }
        }
        DevicePhase::AuthFailed => tr("Pairing invalid — re-pair", "配对已失效，请重新配对"),
    }
}

fn device_status_color(device: &DeviceInfo) -> AdaptiveColor {
    match device_phase(device) {
        DevicePhase::Connected => crate::ui::theme::success_color(),
        DevicePhase::Connecting => crate::ui::theme::brand_accent(),
        DevicePhase::Retrying => crate::ui::theme::warning_color(),
        DevicePhase::Unreachable => theme().muted_foreground,
        DevicePhase::AuthFailed => theme().destructive,
    }
}

fn aggregate_device_status(devices: &[DeviceInfo]) -> String {
    let connected = devices
        .iter()
        .filter(|device| device_phase(device) == DevicePhase::Connected)
        .count();
    let active = devices
        .iter()
        .filter(|device| {
            matches!(
                device_phase(device),
                DevicePhase::Connecting | DevicePhase::Retrying
            )
        })
        .count();
    let offline = devices
        .iter()
        .filter(|device| {
            matches!(
                device_phase(device),
                DevicePhase::Unreachable | DevicePhase::AuthFailed
            )
        })
        .count();
    let mut parts = Vec::new();
    if connected > 0 {
        parts.push(tr_count("connected", "已连接", connected));
    }
    if active > 0 {
        parts.push(tr_count("reconnecting", "重连中", active));
    }
    if offline > 0 {
        parts.push(tr_count("offline", "离线", offline));
    }
    parts.join(" · ")
}

fn device_detail_line(device: &DeviceInfo, title: &str, now_ms: i64) -> String {
    let title_lower = title.to_ascii_lowercase();
    let mut parts = Vec::new();
    if let Some(model) = device
        .model
        .as_deref()
        .map(str::trim)
        .filter(|model| !model.is_empty())
        && !title_lower.contains(&model.to_ascii_lowercase())
    {
        parts.push(model.to_owned());
    }
    let os_label = match (
        device
            .os
            .as_deref()
            .map(str::trim)
            .filter(|os| !os.is_empty()),
        device
            .os_version
            .as_deref()
            .map(str::trim)
            .filter(|version| !version.is_empty()),
    ) {
        (Some(os), Some(version)) => Some(format!("{os} {version}")),
        (Some(os), None) => Some(os.to_owned()),
        (None, Some(_)) | (None, None) => None,
    };
    if let Some(os_label) = os_label
        && !title_lower.contains(&os_label.to_ascii_lowercase())
    {
        parts.push(os_label);
    }
    if let Some(transport) = device.transport.as_deref() {
        let label = match transport {
            "relay" => tr("Relay", "中继"),
            "direct" => tr("LAN direct", "局域网直连"),
            _ => String::new(),
        };
        if !label.is_empty() {
            parts.push(label);
        }
    }
    if let Some(seen) = relative_last_seen(device.last_connected_at_ms, now_ms) {
        parts.push(format!("{} {}", tr("Last online", "上次在线"), seen));
    }
    parts.join(" · ")
}

#[derive(Clone, Copy)]
pub(crate) struct Share {
    owner: Owner,
    phase: Signal<Phase>,
    pub(super) relay_lines: Signal<Vec<RelayLine>>,
    pub(super) selected_relay: Signal<RelaySelection>,
    pub(super) device_name: Signal<Option<String>>,
    pub(super) host_info: Signal<HostInfo>,
    settings_dir: Stored<PathBuf>,
    devices: Signal<Vec<DeviceInfo>>,
    now_ms: Signal<i64>,
    ticket: Stored<String>,
    invitation_received: Signal<Option<std::time::Instant>>,
    bridge: Stored<Option<mpsc::UnboundedSender<BridgeCommand>>>,
    started: Stored<bool>,
    ticker_started: Stored<bool>,
}

impl Share {
    pub(crate) fn new(store: Store) -> Self {
        let dir = store.daemon_dir();
        let settings = crate::state::load_mobile_settings(&dir);
        Self {
            owner: Owner::current(),
            phase: signal(Phase::Off),
            relay_lines: signal(settings.relay_lines),
            selected_relay: signal(settings.selected_relay),
            device_name: signal(settings.device_name),
            host_info: signal(crate::host_info::detect()),
            devices: signal(Vec::new()),
            now_ms: signal(now_millis()),
            settings_dir: stored(dir),
            ticket: stored(String::new()),
            invitation_received: signal(None),
            bridge: stored(None),
            started: stored(false),
            ticker_started: stored(false),
        }
    }

    fn persist_settings(self) {
        let file = MobileSettingsFile {
            relay_lines: self.relay_lines.with_untracked(|lines| lines.clone()),
            selected_relay: self
                .selected_relay
                .with_untracked(|selection| selection.clone()),
            device_name: self.device_name.with_untracked(|name| name.clone()),
        };
        self.settings_dir.with(|dir| {
            if let Err(error) = crate::state::save_mobile_settings(dir, &file) {
                eprintln!("peno-desktop: failed to save mobile settings: {error}");
            }
        });
    }

    pub(super) fn selected_address(self) -> String {
        match self
            .selected_relay
            .with_untracked(|selection| selection.clone())
        {
            RelaySelection::Official => peno_link::default_relay_url(),
            RelaySelection::Custom { id } => self
                .relay_lines
                .with_untracked(|lines| {
                    lines
                        .iter()
                        .find(|line| line.id == id)
                        .map(|line| line.url.clone())
                })
                .unwrap_or_else(peno_link::default_relay_url),
        }
    }

    pub(super) fn select_relay(self, selection: RelaySelection) {
        if self.busy() {
            return;
        }
        if let RelaySelection::Custom { id } = &selection
            && !self
                .relay_lines
                .with_untracked(|lines| lines.iter().any(|line| &line.id == id))
        {
            return;
        }
        if self
            .selected_relay
            .with_untracked(|current| current == &selection)
        {
            return;
        }
        self.selected_relay.set(selection);
        self.persist_settings();
    }

    pub(super) fn save_relay_line(
        self,
        editing_id: Option<String>,
        name: &str,
        address: &str,
    ) -> Result<String, RouteInputError> {
        let lines = self.relay_lines.with_untracked(|lines| lines.clone());
        let (name, url) =
            crate::state::validate_route_input(editing_id.as_deref(), name, address, &lines)?;
        let id = match editing_id {
            Some(id) => {
                self.relay_lines.update(|lines| {
                    if let Some(line) = lines.iter_mut().find(|line| line.id == id) {
                        line.name = name;
                        line.url = url;
                    }
                });
                id
            }
            None => {
                let id = crate::state::next_route_id(&lines);
                self.relay_lines.update(|lines| {
                    lines.push(RelayLine {
                        id: id.clone(),
                        name,
                        url,
                    });
                });
                self.selected_relay
                    .set(RelaySelection::Custom { id: id.clone() });
                id
            }
        };
        self.persist_settings();
        Ok(id)
    }

    pub(super) fn remove_relay_line(self, id: &str) {
        if self.busy() {
            return;
        }
        self.relay_lines
            .update(|lines| lines.retain(|line| line.id != id));
        if self.selected_relay.with_untracked(|selection| {
            matches!(selection, RelaySelection::Custom { id: selected } if selected == id)
        }) {
            self.selected_relay.set(RelaySelection::Official);
        }
        self.persist_settings();
    }

    pub(super) fn default_device_name(self) -> String {
        self.host_info
            .with(|info| info.computer_name.clone())
            .unwrap_or_else(|| tr("This computer", "这台电脑"))
    }

    pub(super) fn display_device_name(self) -> String {
        self.device_name
            .with(|name| name.clone())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| self.default_device_name())
    }

    pub(super) fn set_device_name(self, raw: &str) {
        let default_name = self
            .host_info
            .with_untracked(|info| info.computer_name.clone());
        let next = crate::state::normalize_device_name_text(raw)
            .filter(|name| default_name.as_deref() != Some(name.as_str()));
        if self.device_name.with_untracked(|current| current != &next) {
            self.device_name.set(next);
            self.persist_settings();
        }
    }

    pub(super) fn device_status_label(self) -> String {
        self.devices.with(|devices| {
            if !devices.is_empty() {
                return aggregate_device_status(devices);
            }
            match self.phase.get() {
                Phase::Off => tr("Not connected", "未连接"),
                Phase::Failed(_) => tr("Connection failed", "连接失败"),
                _ => tr("Waiting for phone", "等待手机"),
            }
        })
    }

    pub(super) fn busy(self) -> bool {
        !matches!(self.phase.get(), Phase::Off | Phase::Failed(_))
    }

    fn ensure_bridge(self, store: Store) {
        if !self.ticker_started.replace(true) {
            let owner = self.owner;
            owner.run(|| {
                spawn(async move {
                    let mut ticker = tokio::time::interval(Duration::from_secs(60));
                    ticker.tick().await;
                    loop {
                        ticker.tick().await;
                        self.now_ms.set(now_millis());
                    }
                });
            });
        }
        if self.started.replace(true) {
            return;
        }
        let (sender, receiver) = mpsc::unbounded_channel();
        self.bridge.replace(Some(sender));
        self.owner.run(|| {
            spawn(async move {
                self.run_bridge(store, receiver).await;
            });
        });
    }

    pub(crate) fn auto_resume(self, store: Store) {
        if std::env::var_os("NSH_PENO_NO_STATE").is_some() {
            return;
        }
        self.ensure_bridge(store);
    }

    fn start(self, store: Store) {
        if self.busy() {
            return;
        }
        self.ticket.replace(String::new());
        self.ensure_bridge(store);
        let address = self.selected_address();
        let sent = self.bridge.with(|sender| {
            sender
                .as_ref()
                .is_some_and(|sender| sender.send(BridgeCommand::Begin { address }).is_ok())
        });
        self.phase.set(if sent {
            Phase::Connecting
        } else {
            Phase::Failed(Failure::Transport)
        });
    }

    fn confirm(self) {
        if !matches!(self.phase.get(), Phase::Verify(_)) {
            return;
        }
        let sent = self.bridge.with(|sender| {
            sender
                .as_ref()
                .is_some_and(|sender| sender.send(BridgeCommand::Confirm).is_ok())
        });
        if sent {
            self.phase.set(Phase::Confirmed);
        }
    }

    fn stop(self) {
        let sent = self.bridge.with(|sender| {
            sender
                .as_ref()
                .is_some_and(|sender| sender.send(BridgeCommand::Forget).is_ok())
        });
        if !sent {
            self.ticket.replace(String::new());
            self.phase.set(Phase::Off);
        }
    }

    fn disconnect_device(self, link_id: u64) {
        let _ = self.bridge.with(|sender| {
            sender
                .as_ref()
                .is_some_and(|sender| sender.send(BridgeCommand::ForgetDevice { link_id }).is_ok())
        });
    }

    fn confirm_disconnect_device(self, link_id: u64, pairing_id: String, name: String) {
        let title = tr("Unpair {name}?", "解除与{name}的配对？").replace("{name}", &name);
        spawn(async move {
            let answer = nsh_base::alert_dialog()
                .title(title)
                .description(tr(
                    "Removes the pairing from this computer and the phone. Desktop sessions are not deleted.",
                    "将解除电脑端与手机端的配对；电脑端会话不会删除。",
                ))
                .cancel("cancel", tr("Cancel", "取消"))
                .destructive("unpair", tr("Unpair", "解除配对"))
                .show()
                .await;
            // The phone can unpair itself while the confirmation is open.
            if answer.is_ok_and(|answer| answer.action.as_deref() == Some("unpair"))
                && self.devices.with_untracked(|devices| {
                    devices
                        .iter()
                        .any(|device| device.link_id == link_id && device.pairing_id == pairing_id)
                })
            {
                self.disconnect_device(link_id);
            }
        });
    }

    fn set_alias(self, link_id: u64, raw: &str) {
        let alias = crate::state::normalize_device_name_text(raw);
        let _ = self.bridge.with(|sender| {
            sender.as_ref().is_some_and(|sender| {
                sender
                    .send(BridgeCommand::SetAlias { link_id, alias })
                    .is_ok()
            })
        });
    }

    fn retry_device(self, link_id: u64) {
        let _ = self.bridge.with(|sender| {
            sender
                .as_ref()
                .is_some_and(|sender| sender.send(BridgeCommand::RetryDevice { link_id }).is_ok())
        });
    }

    fn apply_status(self, status: HostStatus) {
        match status {
            HostStatus::Off => {
                self.ticket.replace(String::new());
                self.phase.set(Phase::Off);
            }
            HostStatus::Connecting => self.phase.set(Phase::Connecting),
            HostStatus::Invite => {
                if !matches!(
                    self.phase.get(),
                    Phase::Invite | Phase::Copied | Phase::CopyFailed
                ) {
                    self.phase.set(Phase::Invite);
                }
            }
            HostStatus::Confirmed => self.phase.set(Phase::Confirmed),
            HostStatus::Online => {
                if self.busy() {
                    self.ticket.replace(String::new());
                    self.phase.set(Phase::Off);
                }
            }
            HostStatus::Reconnecting => {}
            HostStatus::Failed { failure } => {
                if self.busy() {
                    self.ticket.replace(String::new());
                    self.phase.set(Phase::Failed(failure.into()));
                }
            }
        }
    }

    async fn run_bridge(self, store: Store, mut commands: mpsc::UnboundedReceiver<BridgeCommand>) {
        let (stream, token) = match connect_or_spawn_in(store.daemon_dir()).await {
            Ok(found) => found,
            Err(_) => {
                self.bridge_failed();
                return;
            }
        };
        let (reader, mut writer) = stream.into_split();
        let mut lines = BufReader::new(reader).lines();
        if send_desktop(&mut writer, DesktopMessage::Hello { token })
            .await
            .is_err()
        {
            self.bridge_failed();
            return;
        }
        let welcome = match tokio::time::timeout(Duration::from_secs(5), lines.next_line()).await {
            Ok(Ok(Some(line))) => serde_json::from_str::<ServerMessage>(&line).ok(),
            _ => None,
        };
        let Some(ServerMessage::Welcome {
            saved_address,
            build,
        }) = welcome
        else {
            self.bridge_failed();
            return;
        };
        if build.as_deref() != Some(peno_daemon::local::BUILD_ID) {
            self.bridge_failed();
            return;
        }
        let _ = saved_address;
        loop {
            tokio::select! {
                biased;
                command = commands.recv() => match command {
                    Some(BridgeCommand::Begin { address }) => {
                        self.ticket.replace(String::new());
                        self.phase.set(Phase::Connecting);
                        if send_desktop(
                            &mut writer,
                            DesktopMessage::Begin { address },
                        )
                        .await
                        .is_err()
                        {
                            break;
                        }
                    }
                    Some(BridgeCommand::Confirm) => {
                        if send_desktop(&mut writer, DesktopMessage::Confirm).await.is_err() {
                            break;
                        }
                    }
                    Some(BridgeCommand::Forget) => {
                        if send_desktop(&mut writer, DesktopMessage::Forget).await.is_err() {
                            break;
                        }
                    }
                    Some(BridgeCommand::ForgetDevice { link_id }) => {
                        if send_desktop(&mut writer, DesktopMessage::ForgetDevice { link_id })
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                    Some(BridgeCommand::SetAlias { link_id, alias }) => {
                        if send_desktop(&mut writer, DesktopMessage::SetAlias { link_id, alias })
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                    Some(BridgeCommand::RetryDevice { link_id }) => {
                        if send_desktop(&mut writer, DesktopMessage::RetryDevice { link_id })
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                    None => break,
                },
                line = lines.next_line() => match line {
                    Ok(Some(line)) => match serde_json::from_str::<ServerMessage>(&line) {
                        Ok(ServerMessage::Welcome { .. }) => {}
                        Ok(ServerMessage::Status { status }) => self.apply_status(status),
                        Ok(ServerMessage::Invitation { ticket }) => {
                            self.ticket.replace(ticket);
                            self.invitation_received.set(Some(std::time::Instant::now()));
                            self.phase.set(Phase::Invite);
                        }
                        Ok(ServerMessage::Verify { code }) => {
                            self.ticket.replace(String::new());
                            self.phase.set(Phase::Verify(code));
                        }
                        Ok(ServerMessage::Devices { devices }) => self.devices.set(devices),
                        Ok(_) => {}
                        Err(_) => break,
                    },
                    _ => break,
                },
            }
        }
        self.bridge_failed();
    }

    fn bridge_failed(self) {
        self.bridge.replace(None);
        self.started.replace(false);
        self.ticket.replace(String::new());
        if self.phase.get() != Phase::Off {
            self.phase.set(Phase::Failed(Failure::Transport));
        }
    }

    fn status(self, store: Store) -> String {
        match self.phase.get() {
            Phase::Off if self.devices.with(|devices| !devices.is_empty()) => tr(
                "Paired phones reconnect automatically. Generate another pairing code to add a device.",
                "已配对的手机会自动重连，可继续生成配对码添加新设备。",
            ),
            Phase::Off => tr(
                "Pair once with a private pairing code. The phone reconnects automatically afterwards.",
                "使用私密配对码配对一次，之后手机会自动重连。",
            ),
            Phase::Connecting => tr("Generating pairing code…", "正在生成配对码…"),
            Phase::Invite | Phase::Copied => {
                // The daemon enforces expiry. Its IPC message contains the ticket,
                // not its issue time; estimate the remaining TTL from receipt.
                let Some(received) = self.invitation_received.get() else {
                    return tr("Generating pairing code…", "正在生成配对码…");
                };
                let elapsed = store
                    .clock_signal()
                    .get()
                    .saturating_duration_since(received)
                    .as_secs();
                let left = peno_link::link::OFFER_TTL_SECONDS.saturating_sub(elapsed);
                let template = if self.phase.get() == Phase::Copied {
                    tr(
                        "Paste the pairing code in Peno on your phone and tap Connect. It expires in {time}. Do not forward it.",
                        "请在手机端 Peno 中粘贴配对码，点击「连接」。配对码将在 {time} 后失效，请勿转发。",
                    )
                } else {
                    tr(
                        "Scan with Peno or your iPhone camera, or paste the private pairing code on your phone. It expires in {time}. Do not forward it.",
                        "请用手机端 Peno 或 iPhone 相机扫码，或在手机上粘贴私密配对码。配对码将在 {time} 后失效，请勿转发。",
                    )
                };
                template.replace("{time}", &format!("{}:{:02}", left / 60, left % 60))
            }
            Phase::CopyFailed => tr(
                "Clipboard access was blocked. Scan the code or allow clipboard access and retry.",
                "无法访问剪贴板。请扫码，或允许访问剪贴板后重试。",
            ),
            Phase::Verify(_) => tr(
                "Only allow access if the same code appears on both devices.",
                "请核对手机和电脑上的验证码，仅在一致时允许访问。",
            ),
            Phase::Confirmed => tr("Waiting for confirmation on the phone…", "等待手机确认…"),
            Phase::Failed(Failure::Address) => tr(
                "Choose a valid wss://host/v2/ws relay route in Connection route, or enable LAN access.",
                "请在「连接线路」中选择有效的 wss://主机/v2/ws 中继线路，或开启局域网访问。",
            ),
            Phase::Failed(Failure::Timeout | Failure::Invitation) => tr(
                "Pairing code expired or pairing was removed. Generate another pairing code.",
                "配对码已过期或配对已被移除，请重新生成配对码。",
            ),
            Phase::Failed(Failure::Mismatch | Failure::Protocol) => tr(
                "Verification failed. Generate a new pairing code on a trusted relay.",
                "连接验证失败，请使用可信中继重新生成配对码。",
            ),
            Phase::Failed(Failure::RateLimited) => tr(
                "Rate limited. Retry in one minute.",
                "中继已限流，请稍后重试。",
            ),
            Phase::Failed(Failure::PeerOffline) => tr(
                "The phone is offline. Open the app on your phone and retry.",
                "手机端不在线，请打开手机 App 后重试。",
            ),
            Phase::Failed(Failure::Rejected) => tr(
                "Relay refused this device registration or pairing. Retry to register a fresh host identity, or check your paired devices.",
                "中继拒绝了本次设备注册或配对。请重试以注册新的主机身份，或检查已配对设备。",
            ),
            Phase::Failed(_) => tr(
                "Connection failed. Check the relay and local daemon, then retry.",
                "连接失败，请检查中继和本地 daemon 后重试。",
            ),
        }
    }

    fn scan_phase(self) -> bool {
        matches!(
            self.phase.get(),
            Phase::Invite | Phase::Copied | Phase::CopyFailed
        )
    }

    fn copy_invitation(self) {
        let ticket = self.ticket.get();
        if ticket.is_empty() {
            return;
        }
        let received = self.invitation_received.get_untracked();
        self.owner.run(|| {
            spawn(async move {
                let outcome = set_clipboard_text(ticket).await;
                // A clipboard response must not reopen a cancelled or verified ticket.
                if self.scan_phase() && self.invitation_received.get_untracked() == received {
                    self.phase.set(if outcome == ClipboardWrite::Failed {
                        Phase::CopyFailed
                    } else {
                        Phase::Copied
                    });
                }
            });
        });
    }

    fn start_button(self, store: Store) -> impl IntoElement {
        const QR_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 3h6v6H3zM15 3h6v6h-6zM3 15h6v6H3zM15 15v3h3v3m3-6v1m-7 5h.2m6.8 0h.1"/></svg>"#;
        action_button(
            "share-start",
            move || tr("Generate pairing code", "生成配对码"),
            QR_ICON,
            194.0,
            true,
            move || self.start(store),
        )
    }

    fn cancel_button(self) -> impl IntoElement {
        action_button(
            "share-stop",
            move || tr("Cancel", "取消"),
            "",
            90.0,
            false,
            move || self.stop(),
        )
    }

    fn status_text(self, store: Store) -> impl IntoElement {
        text(move || self.status(store))
            .test_id("share-status")
            .text_sm()
            .line_height(px(21.0))
            .text_color(move || theme().muted_foreground)
    }

    fn scan_panel(self, store: Store) -> impl IntoElement {
        const COPY_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M10 8h9q2 0 2 2v9q0 2-2 2h-9q-2 0-2-2v-9q0-2 2-2ZM15 4q0-2-2-2H5Q3 2 3 4v10q0 2 2 2"/></svg>"#;
        let scan_label = move || match self.phase.get() {
            Phase::Copied => tr("Pairing code copied", "配对码已复制"),
            Phase::CopyFailed => tr("Copy blocked", "复制被拦截"),
            _ => tr("Waiting for scan", "等待手机扫码"),
        };
        let scan_color = move || match self.phase.get() {
            Phase::Copied => palette::success_color(),
            Phase::CopyFailed => theme().destructive,
            _ => theme().foreground,
        };
        view()
            .w_full()
            .min_h(px(192.0))
            .flex_row()
            .items_center()
            .gap_6()
            .child(dynamic(move || {
                let _ = self.invitation_received.get();
                qr::panel(&self.ticket.get(), "share-qr")
            }))
            .child(
                view()
                    .flex_1()
                    .min_w_0()
                    .gap(px(18.0))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .text_color(scan_color)
                            .child(control_icon(palette::signal_icon(), 19.0))
                            .child(
                                text(scan_label)
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD),
                            ),
                    )
                    .child(self.status_text(store))
                    .child(
                        view()
                            .mt_3()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .child(action_button(
                                "share-copy",
                                move || {
                                    if self.phase.get() == Phase::Copied {
                                        tr("Copied", "已复制")
                                    } else {
                                        tr("Copy pairing code", "复制配对码")
                                    }
                                },
                                COPY_ICON,
                                170.0,
                                true,
                                move || self.copy_invitation(),
                            ))
                            .child(self.cancel_button()),
                    ),
            )
    }

    fn verify_panel(self, store: Store) -> impl IntoElement {
        const LOCK_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M6 10h12q2 0 2 2v7q0 2-2 2H6q-2 0-2-2v-7q0-2 2-2ZM7 10V7a5 5 0 0 1 10 0v3m-5 4v3"/></svg>"#;
        view()
            .w_full()
            .min_h(px(192.0))
            .justify_center()
            .gap_4()
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .text_color(move || theme().foreground)
                    .child(control_icon(LOCK_ICON, 19.0))
                    .child(section_title(
                        "Compare with your phone",
                        "请与手机上的验证码核对",
                    )),
            )
            .child(
                text(move || match self.phase.get() {
                    Phase::Verify(code) => code,
                    _ => String::new(),
                })
                .test_id("share-code")
                .font_family("monospace")
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(33.0))
                .text_color(move || theme().foreground),
            )
            .child(self.status_text(store))
            .child(
                view()
                    .flex_row()
                    .gap(px(10.0))
                    .child(action_button(
                        "share-allow",
                        move || tr("Codes match · Allow", "验证码一致，允许访问"),
                        CHECK_ICON,
                        190.0,
                        true,
                        move || self.confirm(),
                    ))
                    .child(self.cancel_button()),
            )
    }

    fn device_row(
        self,
        store: Store,
        device: ReadSignal<DeviceInfo>,
        index: ReadSignal<usize>,
    ) -> impl IntoElement {
        let link_id = device.with_untracked(|device| device.link_id);
        let name = computed(move || device.with(|device| phone_display_name(device, index.get())));
        let detail = computed(move || {
            device.with(|device| device_detail_line(device, &name.get(), self.now_ms.get()))
        });
        let action_label = move |en, zh| format!("{} {}", tr(en, zh), name.get());
        let editing = signal(false);
        let draft = signal(String::new());
        let owner = Owner::current();
        view()
            .test_id(&format!("share-device-{link_id}"))
            .w_full()
            .min_h(px(68.0))
            .py_3()
            .flex_row()
            .items_center()
            .gap(px(14.0))
            .border_b_1()
            .border_b_color(move || theme().border)
            .bg(palette::settings_nav_bg)
            .child(
                view()
                    .w(px(30.0))
                    .items_center()
                    .text_color(move || theme().foreground)
                    .child(control_icon(PHONE_ICON, 21.0)),
            )
            .child(
                view()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(when(
                        move || !editing.get(),
                        move || {
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    view()
                                        .test_id(&format!("share-device-name-{link_id}"))
                                        .min_w_0()
                                        .flex_shrink(1.0)
                                        .child(
                                            text(move || name.get())
                                                .text_size(px(15.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(move || theme().foreground)
                                                .truncate(),
                                        ),
                                )
                                .child(
                                    IconButton::new(
                                        format!("share-device-alias-{link_id}"),
                                        move || action_label("Set alias", "设置别名"),
                                        control_icon(PENCIL_ICON, 14.0),
                                    )
                                    .size(ControlSize::Sm)
                                    .on_press(move || {
                                        draft.set(name.get_untracked());
                                        editing.set(true);
                                    })
                                    .into_element(),
                                )
                        },
                    ))
                    .child(when(
                        move || editing.get(),
                        move || {
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    settings_input(
                                        &format!("share-device-alias-input-{link_id}"),
                                        move || tr("Phone alias", "手机别名"),
                                    )
                                    .flex_1()
                                    .value(draft)
                                    .auto_focus(true)
                                    .select_text_on_focus(true)
                                    .max_length(crate::state::DEVICE_NAME_MAX_CHARS as u32)
                                    .on_change(move |text: &str| draft.set(text.to_owned()))
                                    .on_submit(move |text: &str| {
                                        self.set_alias(link_id, text);
                                        editing.set(false);
                                    })
                                    .on_key_press(
                                        move |key: &str| {
                                            if key == "Escape" {
                                                editing.set(false);
                                            }
                                        },
                                    ),
                                )
                                .child(
                                    Button::tr("Save", "保存")
                                        .size(ControlSize::Sm)
                                        .tone(ButtonTone::Primary)
                                        .on_press(move || {
                                            self.set_alias(link_id, &draft.get_untracked());
                                            editing.set(false);
                                        })
                                        .into_element(),
                                )
                                .child(
                                    Button::tr("Cancel", "取消")
                                        .size(ControlSize::Sm)
                                        .on_press(move || editing.set(false))
                                        .into_element(),
                                )
                        },
                    ))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                view()
                                    .flex_none()
                                    .w(px(7.0))
                                    .h(px(7.0))
                                    .rounded_full()
                                    .bg(move || device.with(device_status_color)),
                            )
                            .child(
                                view()
                                    .test_id(&format!("share-device-status-{link_id}"))
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        text(move || {
                                            device.with(|device| {
                                                device_status_text(device, self.now_ms.get())
                                            })
                                        })
                                        .text_size(px(13.0))
                                        .text_color(move || device.with(device_status_color)),
                                    ),
                            ),
                    )
                    .child(when(
                        move || !detail.get().is_empty(),
                        move || {
                            view()
                                .test_id(&format!("share-device-detail-{link_id}"))
                                .child(
                                    text(move || detail.get())
                                        .text_xs()
                                        .text_color(move || theme().muted_foreground)
                                        .truncate(),
                                )
                        },
                    )),
            )
            .child(when(
                move || device.with(device_phase) == DevicePhase::AuthFailed,
                move || {
                    Button::tr("Re-pair", "重新配对")
                        .size(ControlSize::Sm)
                        .tone(ButtonTone::Outline)
                        .test_id(format!("share-device-repair-{link_id}"))
                        .accessibility_label(move || action_label("Re-pair", "重新配对"))
                        .disabled(move || self.busy())
                        .on_press(move || self.start(store))
                        .into_element()
                },
            ))
            .child(when(
                move || {
                    matches!(
                        device.with(device_phase),
                        DevicePhase::Unreachable | DevicePhase::Retrying
                    )
                },
                move || {
                    Button::tr("Retry", "重试")
                        .size(ControlSize::Sm)
                        .tone(ButtonTone::Outline)
                        .test_id(format!("share-device-retry-{link_id}"))
                        .accessibility_label(move || action_label("Retry", "重试"))
                        .on_press(move || self.retry_device(link_id))
                        .into_element()
                },
            ))
            .child(
                Button::tr("Unpair", "解除配对")
                    .size(ControlSize::Sm)
                    .tone(ButtonTone::Outline)
                    .test_id(format!("share-device-disconnect-{link_id}"))
                    .accessibility_label(move || action_label("Unpair", "解除配对"))
                    .on_press(move || {
                        let pairing_id = device.with_untracked(|device| device.pairing_id.clone());
                        let name = name.get_untracked();
                        owner.run(|| self.confirm_disconnect_device(link_id, pairing_id, name));
                    })
                    .into_element(),
            )
    }

    fn failure_panel(self, store: Store) -> impl IntoElement {
        const WARNING: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M10.4 4a1.8 1.8 0 0 1 3.2 0l8 14a2 2 0 0 1-1.6 3H4a2 2 0 0 1-1.6-3ZM12 9v5m0 3v.2"/></svg>"#;
        view()
            .w_full()
            .min_h(px(192.0))
            .justify_center()
            .gap_6()
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .text_color(move || theme().destructive)
                    .child(control_icon(WARNING, 24.0))
                    .child(
                        text(move || match self.phase.get() {
                            Phase::Failed(Failure::Timeout) => {
                                tr("Pairing code expired", "配对码已过期")
                            }
                            _ => tr("Connection failed", "连接失败"),
                        })
                        .text_size(px(17.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                    ),
            )
            .child(self.status_text(store))
            .child(view().flex_row().child(self.start_button(store)))
    }

    fn pending_panel(self, store: Store) -> impl IntoElement {
        let spin = motion();
        effect(move || {
            if reduce_motion() {
                spin.reset();
            } else {
                spin.play(MotionPreset::Spin);
            }
        });
        view()
            .w_full()
            .min_h(px(84.0))
            .flex_row()
            .items_center()
            .gap_3()
            .child(
                view()
                    .text_color(move || theme().foreground)
                    .bind_motion(&spin)
                    .child(control_icon(palette::signal_icon(), 19.0)),
            )
            .child(view().flex_1().min_w_0().child(self.status_text(store)))
            .child(self.cancel_button())
    }

    pub(super) fn card(self, store: Store) -> impl IntoElement {
        let has_devices = move || self.devices.with(|devices| !devices.is_empty());
        let idle = move || matches!(self.phase.get(), Phase::Off);
        view()
            .w_full()
            .gap(px(18.0))
            .child(section_title("Pair a phone", "配对手机"))
            .child(
                when(
                    move || idle() && !has_devices(),
                    move || {
                        view()
                            .flex_row()
                            .min_h(px(44.0))
                            .items_center()
                            .justify_between()
                            .gap_6()
                            .mb_4()
                            .child(
                                view()
                                    .flex_1()
                                    .min_w_0()
                                    .max_w(px(368.0))
                                    .child(self.status_text(store)),
                            )
                            .child(self.start_button(store))
                    },
                )
                .otherwise(move || {
                    view()
                        .w_full()
                        .p(px(19.0))
                        .gap_5()
                        .rounded(px(CARD_RADIUS))
                        .border_curve(BorderCurve::Continuous)
                        .border_1()
                        .border_color(move || theme().border)
                        .bg(palette::settings_nav_bg)
                        .child(when(
                            move || self.scan_phase(),
                            move || self.scan_panel(store),
                        ))
                        .child(when(
                            move || matches!(self.phase.get(), Phase::Verify(_)),
                            move || self.verify_panel(store),
                        ))
                        .child(when(
                            move || matches!(self.phase.get(), Phase::Failed(_)),
                            move || self.failure_panel(store),
                        ))
                        .child(when(
                            move || {
                                matches!(self.phase.get(), Phase::Connecting | Phase::Confirmed)
                            },
                            move || self.pending_panel(store),
                        ))
                        .child(when(has_devices, move || {
                            view().test_id("share-devices").w_full().child(each(
                                self.devices,
                                |device: &DeviceInfo| device.pairing_id.clone(),
                                move |device, index| self.device_row(store, device, index),
                            ))
                        }))
                        .child(when(idle, move || {
                            view()
                                .flex_row()
                                .items_center()
                                .gap_6()
                                .child(view().flex_1().min_w_0().child(self.status_text(store)))
                                .child(self.start_button(store))
                        }))
                }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use peno_daemon::local::DeviceState;

    fn device(
        link_id: u64,
        name: Option<&str>,
        alias: Option<&str>,
        phase: DevicePhase,
    ) -> DeviceInfo {
        DeviceInfo {
            link_id,
            pairing_id: format!("pair-{link_id}"),
            name: name.map(str::to_owned),
            model: None,
            os: None,
            os_version: None,
            alias: alias.map(str::to_owned),
            state: DeviceState::Reconnecting,
            phase,
            reconnect_attempts: 0,
            last_connected_at_ms: None,
            last_failure: None,
            transport: None,
        }
    }

    #[test]
    fn phone_display_name_prefers_alias_then_personal_name_then_model_then_stable_number() {
        assert_eq!(
            phone_display_name(
                &device(
                    1,
                    Some("iPhone"),
                    Some("Desk phone"),
                    DevicePhase::Connected
                ),
                0
            ),
            "Desk phone"
        );
        assert_eq!(
            phone_display_name(
                &device(1, Some("Work iPhone"), None, DevicePhase::Connected),
                0
            ),
            "Work iPhone"
        );
        let mut modeled = device(1, Some("iPhone"), None, DevicePhase::Connected);
        modeled.model = Some("iPad".into());
        assert_eq!(phone_display_name(&modeled, 0), "iPad");
        assert_eq!(
            phone_display_name(&device(1, Some("iPhone"), None, DevicePhase::Connected), 0),
            "iPhone"
        );
        assert_eq!(
            phone_display_name(&device(2, None, None, DevicePhase::Connecting), 1),
            "Phone 2"
        );
        assert_eq!(
            phone_display_name(
                &device(1, Some("Peno Phone"), None, DevicePhase::Connected),
                0
            ),
            "Peno Phone"
        );
    }

    #[test]
    fn detail_line_lists_model_os_transport_and_last_seen_without_duplicates() {
        let now = 1_700_000_000_000;
        let mut device = device(1, Some("Work iPhone"), None, DevicePhase::Connected);
        device.model = Some("iPhone".into());
        device.os = Some("iOS".into());
        device.os_version = Some("18.1".into());
        device.transport = Some("relay".into());
        device.last_connected_at_ms = Some(now - 120_000);
        assert_eq!(
            device_detail_line(&device, "Desk", now),
            "iPhone · iOS 18.1 · Relay · Last online 2m ago"
        );
        // A title that already carries the model keeps the detail line compact.
        assert_eq!(
            device_detail_line(&device, &phone_display_name(&device, 0), now),
            "iOS 18.1 · Relay · Last online 2m ago"
        );
    }

    #[test]
    fn status_text_distinguishes_phases_and_relative_last_seen() {
        let now = 1_700_000_000_000;
        let mut connected = device(1, Some("Phone One"), None, DevicePhase::Connected);
        assert_eq!(device_status_text(&connected, now), "Connected");

        connected.phase = DevicePhase::Retrying;
        connected.reconnect_attempts = 5;
        assert_eq!(
            device_status_text(&connected, now),
            "Reconnecting · attempt 5"
        );

        connected.phase = DevicePhase::Unreachable;
        connected.last_connected_at_ms = Some(now - 3_600_000 * 5);
        assert_eq!(
            device_status_text(&connected, now),
            "Unreachable · Last online 5h ago"
        );

        connected.transport = Some("direct".into());
        assert_eq!(
            device_status_text(&connected, now),
            "Offline · same Wi-Fi only · Last online 5h ago"
        );

        connected.phase = DevicePhase::AuthFailed;
        assert_eq!(
            device_status_text(&connected, now),
            "Pairing invalid — re-pair"
        );
    }

    #[test]
    fn aggregate_status_counts_devices_by_verdict() {
        let devices = vec![
            device(1, None, None, DevicePhase::Connected),
            device(2, None, None, DevicePhase::Retrying),
            device(3, None, None, DevicePhase::Unreachable),
        ];
        assert_eq!(
            aggregate_device_status(&devices),
            "1 connected · 1 reconnecting · 1 offline"
        );
    }
}
