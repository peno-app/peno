//! Mobile sharing UI. The daemon owns the relay host, pairing and session
//! dispatch; this window connects over local IPC for pairing controls and
//! status updates.

use super::{CARD_RADIUS, PHONE_ICON, action_button, control_icon, palette, qr, section_title};
use crate::host_info::HostInfo;
use crate::i18n::tr;
use crate::state::{MobileSettingsFile, RelayLine, RelaySelection, RouteInputError, Store};
use crate::ui::controls::{Button, ButtonTone, CHECK_ICON};
use nsh_base::theme;
use nsh_core::prelude::*;
use peno_daemon::local::{
    DesktopMessage, DeviceInfo, DeviceState, HostStatus, ServerMessage, connect_or_spawn_in,
    send_line,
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
}

async fn send_desktop(writer: &mut OwnedWriteHalf, message: DesktopMessage) -> std::io::Result<()> {
    send_line(writer, &message).await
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
    ticket: Stored<String>,
    invitation_received: Signal<Option<std::time::Instant>>,
    bridge: Stored<Option<mpsc::UnboundedSender<BridgeCommand>>>,
    started: Stored<bool>,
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
            settings_dir: stored(dir),
            ticket: stored(String::new()),
            invitation_received: signal(None),
            bridge: stored(None),
            started: stored(false),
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

    pub(super) fn busy(self) -> bool {
        !matches!(self.phase.get(), Phase::Off | Phase::Failed(_))
    }

    fn ensure_bridge(self, store: Store) {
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
        let Some(ServerMessage::Welcome { saved_address }) = welcome else {
            self.bridge_failed();
            return;
        };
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
            Phase::Off => tr(
                "Pair a phone to follow sessions and answer approvals while you’re away.",
                "配对手机后，离开电脑也能查看会话并处理审批。",
            ),
            Phase::Connecting => tr("Preparing invitation…", "正在准备邀请…"),
            Phase::Invite | Phase::Copied => {
                // The daemon enforces expiry. Its IPC message contains the ticket,
                // not its issue time; estimate the remaining TTL from receipt.
                let Some(received) = self.invitation_received.get() else {
                    return tr("Preparing invitation…", "正在准备邀请…");
                };
                let elapsed = store
                    .clock_signal()
                    .get()
                    .saturating_duration_since(received)
                    .as_secs();
                let left = peno_link::link::OFFER_TTL_SECONDS.saturating_sub(elapsed);
                let template = if self.phase.get() == Phase::Copied {
                    tr(
                        "Paste the invitation in Peno on your phone. It expires in {time}.",
                        "请在手机端 Peno 中粘贴邀请，邀请将在 {time} 后失效。",
                    )
                } else {
                    tr(
                        "Scan this code in Peno on your phone. The invitation expires in {time}.",
                        "请用手机端 Peno 扫码，邀请将在 {time} 后失效。",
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
                "Invitation expired or pairing was removed. Create another invitation.",
                "邀请已过期或配对已被移除，请重新生成邀请。",
            ),
            Phase::Failed(Failure::Mismatch | Failure::Protocol) => tr(
                "Verification failed. Generate a new invitation on a trusted relay.",
                "连接验证失败，请使用可信中继重新生成邀请。",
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
            move || tr("Create invitation", "生成会话邀请"),
            QR_ICON,
            176.0,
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
            Phase::Copied => tr("Invitation copied", "邀请已复制"),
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
                                        tr("Copy invitation", "复制邀请")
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

    fn device_row(self, device: ReadSignal<DeviceInfo>) -> impl IntoElement {
        let link_id = device.with_untracked(|device| device.link_id);
        let name = move || {
            device
                .with(|device| device.name.clone())
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| tr("Phone", "手机"))
        };
        let online = move || device.with(|device| device.state == DeviceState::Online);
        let owner = Owner::current();
        view().test_id(&format!("share-device-{link_id}"))
            .w_full().min_h(px(68.0)).flex_row().items_center().gap(px(14.0))
            .border_b_1().border_b_color(move || theme().border)
            .bg(palette::settings_nav_bg)
            .child(view().w(px(30.0)).items_center().text_color(move || theme().foreground).child(control_icon(PHONE_ICON, 21.0)))
            .child(view().flex_1().min_w_0().gap_1()
                .child(view().test_id(&format!("share-device-name-{link_id}")).child(
                    text(name).text_size(px(15.0)).font_weight(FontWeight::MEDIUM).text_color(move || theme().foreground).truncate()))
                .child(view().test_id(&format!("share-device-status-{link_id}")).child(
                    text(move || if online() { tr("Connected", "已连接") } else { tr("Reconnecting…", "重连中…") })
                        .text_size(px(13.0)).text_color(move || if online() { palette::success_color() } else { palette::accent_ink() }))))
            .child(view().min_w(px(111.0)).child(Button::tr("Disconnect", "断开连接")
                .tone(ButtonTone::Outline)
                .test_id(format!("share-device-disconnect-{link_id}"))
                .accessibility_label(move || format!("{} {}", tr("Disconnect", "断开连接"), name()))
                .on_press(move || {
                    let pairing_id = device.with_untracked(|d| d.pairing_id.clone());
                    let title = tr("Disconnect {name}?", "断开与{name}的连接？").replace("{name}", &name());
                    owner.run(|| spawn(async move {
                        let answer = nsh_base::alert_dialog().title(title)
                            .description(tr("This phone will need a new invitation to reconnect. Your sessions will stay on this computer.",
                                "这台手机需要新的邀请才能重新连接。会话将保留在这台电脑上。"))
                            .cancel("cancel", tr("Cancel", "取消"))
                            .destructive("disconnect", tr("Disconnect", "断开连接"))
                            .show().await;
                        if answer.is_ok_and(|answer| answer.action.as_deref() == Some("disconnect"))
                            && self.devices.with_untracked(|devices| devices.iter().any(|d| d.link_id == link_id && d.pairing_id == pairing_id)) {
                            self.disconnect_device(link_id);
                        }
                    }));
                }).into_element()))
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
                                tr("Invitation expired", "邀请已过期")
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
            .child(section_title("Share sessions", "共享会话"))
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
                                move |device, _| self.device_row(device),
                            ))
                        }))
                        .child(when(idle, move || {
                            view().flex_row().child(self.start_button(store))
                        }))
                }),
            )
    }
}
