//! Mobile sharing UI. The daemon owns the relay host, pairing and session
//! dispatch; this window connects over local IPC for pairing controls and
//! status updates.

use super::{Button, ButtonTone, ControlSize, qr, settings_card};
use crate::host_info::HostInfo;
use crate::i18n::{tr, tr_ago, tr_count};
use crate::state::{MobileSettingsFile, RelayLine, RelaySelection, RouteInputError, Store};
use crate::ui::controls::IconButton;
use nsh_base::theme;
use nsh_core::element::{AdaptiveColor, ImageSrc, input, svg};
use nsh_core::prelude::*;
use nsh_core::{DialogButton, DialogButtonStyle};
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

const PENCIL_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21.17 6.81a2.83 2.83 0 0 0-4-4L3.84 16.17a2 2 0 0 0-.5.83l-1.32 4.35a.5.5 0 0 0 .62.62l4.35-1.32a2 2 0 0 0 .83-.5z"/><path d="m15 5 4 4"/></svg>"#;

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
        let devices = self.devices.get();
        if !devices.is_empty() {
            return aggregate_device_status(&devices);
        }
        match self.phase.with(|phase| phase.clone()) {
            Phase::Connecting | Phase::Invite | Phase::Verify(_) | Phase::Confirmed => {
                tr("Waiting for phone", "等待手机")
            }
            Phase::Failed(_) => tr("Connection failed", "连接失败"),
            Phase::Copied | Phase::CopyFailed | Phase::Off => tr("Not connected", "未连接"),
        }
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

    fn confirm_disconnect_device(self, link_id: u64, name: String) {
        spawn(async move {
            let answer = nsh_core::element::dialog(AlertDialogRequest {
                id: 0,
                title: Some(tr("Unpair this phone?", "解除这台手机的配对？")),
                message: Some(format!(
                    "{name} — {}",
                    tr(
                        "Removes the pairing from this computer and the phone. Desktop sessions are not deleted.",
                        "将解除电脑端与手机端的配对；电脑端会话不会删除。"
                    )
                )),
                buttons: vec![
                    DialogButton {
                        text: tr("Cancel", "取消"),
                        style: DialogButtonStyle::Cancel,
                    },
                    DialogButton {
                        text: tr("Unpair", "解除配对"),
                        style: DialogButtonStyle::Destructive,
                    },
                ],
                cancelable: true,
                sheet: false,
                input: None,
            })
            .await;
            if answer.index == 1 {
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
        if self.phase.get() != Phase::Off {
            self.phase.set(Phase::Failed(Failure::Transport));
        }
    }

    fn status(self) -> String {
        match self.phase.get() {
            Phase::Off if !self.devices.get().is_empty() => tr(
                "Paired phones stay listed below and reconnect automatically. Generate another pairing code to add a device.",
                "已配对的手机显示在下方并会自动重连，可继续生成配对码添加新设备。",
            ),
            Phase::Off => tr(
                "Pair once with a private pairing code. The phone reconnects automatically afterwards.",
                "使用私密配对码配对一次，之后手机会自动重连。",
            ),
            Phase::Connecting => tr("Generating pairing code…", "正在生成配对码…"),
            Phase::Invite => tr(
                "Scan this QR code with your iPhone Camera, or paste the private pairing code into Connect desktop within 5 minutes. Do not forward.",
                "请在 5 分钟内用 iPhone 相机扫描二维码，或将私密配对码粘贴到手机「连接桌面」。请勿转发。",
            ),
            Phase::Copied => tr(
                "Pairing code copied. Scan the QR code or paste it on your phone and tap Connect.",
                "已复制配对码。请扫码或在手机端粘贴，点击「连接」。",
            ),
            Phase::CopyFailed => tr(
                "Clipboard access was blocked. Select and copy the peno://pair?… pairing code manually.",
                "读取剪贴板被系统拦截。请手动选择并复制 peno://pair? 开头的配对码。",
            ),
            Phase::Verify(_) => tr(
                "Compare both codes. Only allow access if they match.",
                "请核对手机和桌面上的验证码，仅在一致时允许访问。",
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
        self.phase.set(Phase::Copied);
        let owner = self.owner;
        owner.run(|| {
            spawn(async move {
                let outcome = set_clipboard_text(ticket).await;
                self.phase.set(if outcome == ClipboardWrite::Failed {
                    Phase::CopyFailed
                } else {
                    Phase::Copied
                });
            });
        });
    }

    fn scan_panel(self) -> impl IntoElement {
        let scan_label = move || match self.phase.get() {
            Phase::Copied => tr("Pairing code copied", "配对码已复制"),
            Phase::CopyFailed => tr("Copy blocked", "复制被拦截"),
            _ => tr("Waiting for scan", "等待手机扫码"),
        };
        let scan_color = move || match self.phase.get() {
            Phase::Copied => crate::ui::theme::success_color(),
            Phase::CopyFailed => theme().destructive,
            _ => crate::ui::theme::brand_accent(),
        };
        view()
            .w_full()
            .flex_row()
            .items_center()
            .gap(px(24.0))
            .p(px(18.0))
            .rounded(px(14.0))
            .border_curve(BorderCurve::Continuous)
            .border_1()
            .border_color(move || theme().border)
            .bg(move || theme().background)
            .child(qr::panel(&self.ticket.get(), "share-qr"))
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(7.0))
                            .child(
                                view()
                                    .flex_none()
                                    .w(px(7.0))
                                    .h(px(7.0))
                                    .rounded_full()
                                    .bg(scan_color),
                            )
                            .child(
                                text(scan_label)
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(scan_color),
                            ),
                    )
                    .child(
                        text(move || {
                            tr(
                                "The phone opens the app and connects automatically after scanning.",
                                "扫码后手机会自动打开 App 并连接。",
                            )
                        })
                        .text_size(px(12.5))
                        .line_height(px(19.0))
                        .text_color(move || theme().muted_foreground),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                Button::new(move || {
                                    if self.phase.get() == Phase::Copied {
                                        tr("Copied", "已复制").to_owned()
                                    } else {
                                        tr("Copy pairing code", "复制配对码").to_owned()
                                    }
                                })
                                .size(ControlSize::Md)
                                .tone(ButtonTone::Primary)
                                .test_id("share-copy")
                                .on_press(move || self.copy_invitation())
                                .into_element(),
                            )
                            .child(
                                Button::tr("Cancel", "取消")
                                    .size(ControlSize::Md)
                                    .test_id("share-stop")
                                    .on_press(move || self.stop())
                                    .into_element(),
                            ),
                    ),
            )
    }

    fn device_row(self, store: Store, device: ReadSignal<DeviceInfo>) -> impl IntoElement {
        const PHONE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect width="14" height="20" x="5" y="2" rx="2" ry="2"/><path d="M12 18h.01"/></svg>"#;
        let link_id = device.with_untracked(|device| device.link_id);
        let index = self.devices.with_untracked(|devices| {
            devices
                .iter()
                .position(|item| item.link_id == link_id)
                .unwrap_or(0)
        });
        let editing = signal(false);
        let draft = signal(String::new());
        let row_id = format!("share-device-{link_id}");
        let name_id = format!("share-device-name-{link_id}");
        let alias_id = format!("share-device-alias-{link_id}");
        let alias_input_id = format!("share-device-alias-input-{link_id}");
        let status_id = format!("share-device-status-{link_id}");
        let detail_id = format!("share-device-detail-{link_id}");
        let retry_id = format!("share-device-retry-{link_id}");
        let re_pair_id = format!("share-device-repair-{link_id}");
        let disconnect_id = format!("share-device-disconnect-{link_id}");
        view()
            .test_id(&row_id)
            .w_full()
            .flex_row()
            .items_center()
            .gap(px(12.0))
            .px(px(12.0))
            .py(px(10.0))
            .rounded(px(12.0))
            .border_curve(BorderCurve::Continuous)
            .border_1()
            .border_color(move || theme().border)
            .bg(move || theme().background)
            .child(
                view()
                    .flex_none()
                    .w(px(32.0))
                    .h(px(32.0))
                    .rounded(px(9.0))
                    .bg(crate::ui::theme::nav_selected_bg)
                    .text_color(crate::ui::theme::accent_ink)
                    .items_center()
                    .justify_center()
                    .child(
                        svg(ImageSrc::svg_markup(PHONE_ICON))
                            .w(px(15.0))
                            .h(px(15.0)),
                    ),
            )
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex_col()
                    .gap(px(2.0))
                    .child(when(
                        move || !editing.get(),
                        move || {
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    view().test_id(&name_id).flex_1().min_w(px(0.0)).child(
                                        text(move || phone_display_name(&device.get(), index))
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(move || theme().foreground)
                                            .truncate(),
                                    ),
                                )
                                .child(
                                    IconButton::new(
                                        &alias_id,
                                        move || tr("Set alias", "设置别名"),
                                        svg(ImageSrc::svg_markup(PENCIL_ICON))
                                            .w(px(13.0))
                                            .h(px(13.0)),
                                    )
                                    .size(ControlSize::Sm)
                                    .on_press(move || {
                                        draft.set(phone_display_name(
                                            &device.get_untracked(),
                                            index,
                                        ));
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
                                    input()
                                        .test_id(&alias_input_id)
                                        .accessible(true)
                                        .role(AccessibilityRole::Textbox)
                                        .label(move || tr("Phone alias", "手机别名"))
                                        .value(move || draft.get())
                                        .auto_focus(true)
                                        .select_text_on_focus(true)
                                        .max_length(crate::state::DEVICE_NAME_MAX_CHARS as u32)
                                        .auto_capitalize(AutoCapitalize::None)
                                        .auto_correct(false)
                                        .text_size(px(13.0))
                                        .text_color(move || theme().foreground)
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .h(px(30.0))
                                        .px(px(8.0))
                                        .rounded(px(8.0))
                                        .bg(move || theme().background)
                                        .border_1()
                                        .border_color(crate::ui::theme::accent_line)
                                        .on_change(move |text: &str| draft.set(text.to_owned()))
                                        .on_submit(move |text: &str| {
                                            self.set_alias(link_id, text);
                                            editing.set(false);
                                        })
                                        .on_key_press(move |key: &str| {
                                            if key == "Escape" {
                                                editing.set(false);
                                            }
                                        }),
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
                                    .bg(move || device_status_color(&device.get())),
                            )
                            .child(
                                view().test_id(&status_id).child(
                                    text(move || {
                                        device_status_text(&device.get(), self.now_ms.get())
                                    })
                                    .text_size(px(12.0))
                                    .text_color(move || device_status_color(&device.get()))
                                    .truncate(),
                                ),
                            ),
                    )
                    .child(when(
                        move || {
                            let current = device.get();
                            let title = phone_display_name(&current, index);
                            !device_detail_line(&current, &title, self.now_ms.get()).is_empty()
                        },
                        move || {
                            view().test_id(&detail_id).child(
                                text(move || {
                                    let current = device.get();
                                    let title = phone_display_name(&current, index);
                                    device_detail_line(&current, &title, self.now_ms.get())
                                })
                                .text_size(px(11.5))
                                .text_color(move || theme().muted_foreground)
                                .truncate(),
                            )
                        },
                    )),
            )
            .child(when(
                move || device_phase(&device.get()) == DevicePhase::AuthFailed,
                move || {
                    Button::tr("Re-pair", "重新配对")
                        .size(ControlSize::Sm)
                        .tone(ButtonTone::Outline)
                        .test_id(&re_pair_id)
                        .on_press(move || self.start(store))
                        .into_element()
                },
            ))
            .child(when(
                move || {
                    matches!(
                        device_phase(&device.get()),
                        DevicePhase::Unreachable | DevicePhase::Retrying
                    )
                },
                move || {
                    Button::tr("Retry", "重试")
                        .size(ControlSize::Sm)
                        .tone(ButtonTone::Outline)
                        .test_id(&retry_id)
                        .on_press(move || self.retry_device(link_id))
                        .into_element()
                },
            ))
            .child(
                Button::tr("Unpair", "解除配对")
                    .size(ControlSize::Sm)
                    .tone(ButtonTone::Outline)
                    .test_id(&disconnect_id)
                    .on_press(move || {
                        let name = phone_display_name(&device.get_untracked(), index);
                        self.confirm_disconnect_device(link_id, name);
                    })
                    .into_element(),
            )
    }

    fn devices_panel(self, store: Store) -> impl IntoElement {
        view()
            .test_id("share-devices")
            .w_full()
            .flex_col()
            .gap(px(8.0))
            .child(each(
                move || self.devices.get(),
                |device: &DeviceInfo| device.link_id.to_string(),
                move |device, _| self.device_row(store, device),
            ))
    }

    pub(super) fn card(self, store: Store) -> impl IntoElement {
        let scan_phase = move || self.scan_phase();
        settings_card(
            view()
                .w_full()
                .p(px(20.0))
                .flex_col()
                .gap(px(14.0))
                .child(
                    text(move || tr("Pair a phone", "配对手机"))
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate(),
                )
                .child(
                    text(move || self.status())
                        .test_id("share-status")
                        .text_size(px(13.0))
                        .line_height(px(20.0))
                        .text_color(move || theme().muted_foreground),
                )
                .child(when(
                    move || !self.devices.get().is_empty(),
                    move || self.devices_panel(store),
                ))
                .child(when(scan_phase, move || self.scan_panel()))
                .child(when(
                    move || matches!(self.phase.get(), Phase::Verify(_)),
                    move || {
                        view()
                            .w_full()
                            .flex_col()
                            .items_center()
                            .gap(px(8.0))
                            .px(px(20.0))
                            .py(px(18.0))
                            .rounded(px(14.0))
                            .border_curve(BorderCurve::Continuous)
                            .border_1()
                            .border_color(move || theme().border)
                            .bg(move || theme().background)
                            .child(
                                text(move || tr("Verification code", "验证码"))
                                    .text_size(px(12.0))
                                    .text_color(move || theme().muted_foreground),
                            )
                            .child(
                                text(move || match self.phase.get() {
                                    Phase::Verify(code) => code,
                                    _ => String::new(),
                                })
                                .test_id("share-code")
                                .font_family("monospace")
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(26.0))
                                .text_color(move || theme().foreground),
                            )
                    },
                ))
                .child(when(
                    move || !scan_phase(),
                    move || {
                        view()
                            .flex_row()
                            .gap(px(10.0))
                            .child(when(
                                move || !self.busy(),
                                move || {
                                    Button::tr("Generate pairing code", "生成配对码")
                                        .size(ControlSize::Md)
                                        .tone(ButtonTone::Primary)
                                        .test_id("share-start")
                                        .on_press(move || self.start(store))
                                        .into_element()
                                },
                            ))
                            .child(when(
                                move || matches!(self.phase.get(), Phase::Verify(_)),
                                move || {
                                    Button::tr("Codes match · Allow", "验证码一致，允许访问")
                                        .size(ControlSize::Md)
                                        .tone(ButtonTone::Primary)
                                        .test_id("share-allow")
                                        .on_press(move || self.confirm())
                                        .into_element()
                                },
                            ))
                            .child(when(
                                move || self.busy(),
                                move || {
                                    Button::tr("Cancel", "取消")
                                        .size(ControlSize::Md)
                                        .test_id("share-stop")
                                        .on_press(move || self.stop())
                                        .into_element()
                                },
                            ))
                    },
                )),
        )
    }
}
