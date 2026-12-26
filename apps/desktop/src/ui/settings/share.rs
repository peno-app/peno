//! Mobile sharing UI. The daemon owns the relay host, pairing and session
//! dispatch; this window connects over local IPC for pairing controls and
//! status updates.

use super::{Button, ButtonTone, ControlSize, qr, settings_card};
use crate::host_info::HostInfo;
use crate::i18n::tr;
use crate::state::{MobileSettingsFile, RelayLine, RelaySelection, RouteInputError, Store};
use nsh_base::theme;
use nsh_core::LiveRegion;
use nsh_core::prelude::*;
use peno_daemon::local::{
    DesktopMessage, HostStatus, ServerMessage, connect_or_spawn_in, send_line,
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
    Reconnecting,
    Online,
    Failed(Failure),
}

enum BridgeCommand {
    Begin { address: String },
    Confirm,
    Forget,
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
    ticket: Stored<String>,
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
            settings_dir: stored(dir),
            ticket: stored(String::new()),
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

    pub(super) fn device_status_label(self) -> String {
        match self.phase.with(|phase| phase.clone()) {
            Phase::Online => tr("Connected", "已连接"),
            Phase::Reconnecting => tr("Reconnecting", "重连中"),
            Phase::Connecting => tr("Connecting", "连接中"),
            Phase::Invite
            | Phase::Verify(_)
            | Phase::Confirmed
            | Phase::Copied
            | Phase::CopyFailed => tr("Waiting for phone", "等待手机"),
            Phase::Failed(_) => tr("Connection failed", "连接失败"),
            Phase::Off => tr("Not connected", "未连接"),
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

    fn apply_status(self, status: HostStatus) {
        match status {
            HostStatus::Off => {
                self.ticket.replace(String::new());
                self.phase.set(Phase::Off);
            }
            HostStatus::Connecting => self.phase.set(Phase::Connecting),
            HostStatus::Invite => self.phase.set(Phase::Invite),
            HostStatus::Confirmed => self.phase.set(Phase::Confirmed),
            HostStatus::Online => self.phase.set(Phase::Online),
            HostStatus::Reconnecting => self.phase.set(Phase::Reconnecting),
            HostStatus::Failed { failure } => {
                self.ticket.replace(String::new());
                self.phase.set(Phase::Failed(failure.into()));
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
        if saved_address.is_some() {
            self.phase.set(Phase::Reconnecting);
        }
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
            Phase::Off => tr(
                "Pair once with a private invitation. The phone reconnects automatically afterwards.",
                "使用私密邀请配对一次，之后手机会自动重连。",
            ),
            Phase::Connecting => tr("Preparing invitation…", "正在准备邀请…"),
            Phase::Invite => tr(
                "Scan this QR code with your iPhone Camera, or paste the private invitation into Connect desktop within 5 minutes. Do not forward.",
                "请在 5 分钟内用 iPhone 相机扫描二维码，或将私密邀请粘贴到手机「连接桌面」。请勿转发。",
            ),
            Phase::Copied => tr(
                "Session invitation copied. Scan the QR code or paste it on your phone and tap Connect.",
                "已复制会话邀请。请扫码或在手机端粘贴，点击「连接」。",
            ),
            Phase::CopyFailed => tr(
                "Clipboard access was blocked. Select and copy the peno://pair?… invitation manually.",
                "读取剪贴板被系统拦截。请手动选择并复制 peno://pair? 开头的邀请。",
            ),
            Phase::Verify(_) => tr(
                "Compare both codes. Only allow access if they match.",
                "请核对手机和桌面上的验证码，仅在一致时允许访问。",
            ),
            Phase::Confirmed => tr("Waiting for confirmation on the phone…", "等待手机确认…"),
            Phase::Reconnecting => tr(
                "Connection lost. Reconnecting with the saved pairing…",
                "连接中断，正在使用已保存的配对自动重连…",
            ),
            Phase::Online => tr(
                "Phone paired. You can close Settings; the daemon keeps sessions running.",
                "手机已配对。可以关闭设置，请保持桌面应用运行。",
            ),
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

    pub(crate) fn indicator(self) -> impl IntoElement {
        const PHONE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect width="14" height="20" x="5" y="2" rx="2" ry="2"/><path d="M12 18h.01"/></svg>"#;
        // Looping pulse for the "Reconnecting phone" state. Runs natively on the
        // UI thread and stops automatically once `phase` leaves Reconnecting.
        let reconnecting = move || self.phase.get() == Phase::Reconnecting;
        let dot_breath = motion();
        let ring_pulse = motion();
        let label_breath = motion();
        effect(move || {
            if reconnecting() && !reduce_motion() {
                dot_breath.entering(
                    MotionSpec::new(
                        KeyframeTiming::new(1200.0)
                            .easing(Easing::EaseInOut)
                            .infinite(),
                    )
                    .values(MotionChannel::Opacity, [1.0, 0.3, 1.0]),
                );
                ring_pulse.entering(
                    MotionSpec::new(
                        KeyframeTiming::new(1600.0)
                            .easing(Easing::EaseOut)
                            .infinite(),
                    )
                    .values(MotionChannel::Scale, [1.0, 2.3])
                    .values(MotionChannel::Opacity, [0.45, 0.0]),
                );
                label_breath.entering(
                    MotionSpec::new(
                        KeyframeTiming::new(1600.0)
                            .easing(Easing::EaseInOut)
                            .infinite(),
                    )
                    .values(MotionChannel::Opacity, [1.0, 0.55, 1.0]),
                );
            } else {
                dot_breath.reset();
                ring_pulse.reset();
                label_breath.reset();
            }
        });
        when(
            move || matches!(self.phase.get(), Phase::Online | Phase::Reconnecting),
            move || {
                view()
                    .test_id("share-indicator")
                    .w_full()
                    .flex_none()
                    .h(px(44.0))
                    .px(px(20.0))
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .border_t_1()
                    .border_t_color(move || theme().border)
                    .bg(move || theme().card)
                    .child(
                        view()
                            .role(AccessibilityRole::Status)
                            .accessibility_live_region(|| LiveRegion::Polite)
                            .flex_1()
                            .min_w(px(0.0))
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                view()
                                    .flex_none()
                                    .w(px(24.0))
                                    .h(px(24.0))
                                    .rounded(px(7.0))
                                    .bg(move || crate::ui::theme::nav_selected_bg())
                                    .text_color(move || crate::ui::theme::accent_ink())
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        nsh_core::element::svg(
                                            nsh_core::element::ImageSrc::svg_markup(PHONE_ICON),
                                        )
                                        .w(px(13.0))
                                        .h(px(13.0)),
                                    ),
                            )
                            .child(
                                view()
                                    .relative()
                                    .flex_none()
                                    .w(px(16.0))
                                    .h(px(16.0))
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        view()
                                            .absolute()
                                            .w(px(8.0))
                                            .h(px(8.0))
                                            .rounded_full()
                                            .bg(move || crate::ui::theme::brand_accent())
                                            .bind_motion(&ring_pulse),
                                    )
                                    .child(
                                        view()
                                            .relative()
                                            .w(px(8.0))
                                            .h(px(8.0))
                                            .rounded_full()
                                            .bg(move || {
                                                if self.phase.get() == Phase::Online {
                                                    crate::ui::theme::success_color()
                                                } else {
                                                    crate::ui::theme::brand_accent()
                                                }
                                            })
                                            .bind_motion(&dot_breath)
                                            .transition_colors(),
                                    ),
                            )
                            .child(
                                view().flex_none().bind_motion(&label_breath).child(
                                    text(move || {
                                        if self.phase.get() == Phase::Online {
                                            tr("Sharing with phone", "正与手机共享")
                                        } else {
                                            tr("Reconnecting phone", "正在重连手机")
                                        }
                                    })
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(move || theme().foreground),
                                ),
                            )
                            .child(when(
                                move || self.phase.get() == Phase::Online,
                                move || {
                                    text(move || tr("· Live", "· 实时同步"))
                                        .text_size(px(12.0))
                                        .text_color(move || theme().muted_foreground)
                                },
                            )),
                    )
                    .child(
                        view().flex_none().child(
                            Button::tr("Disconnect", "断开并移除配对")
                                .size(ControlSize::Sm)
                                .tone(ButtonTone::Outline)
                                .test_id("share-disconnect")
                                .on_press(move || self.stop())
                                .into_element(),
                        ),
                    )
            },
        )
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
            Phase::Copied => tr("Invitation copied", "邀请已复制"),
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
                                    .bg(move || scan_color()),
                            )
                            .child(
                                text(scan_label)
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || scan_color()),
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
                                        tr("Copy session invitation", "复制会话邀请").to_owned()
                                    }
                                })
                                .size(ControlSize::Md)
                                .tone(ButtonTone::Primary)
                                .test_id("share-copy")
                                .on_press(move || self.copy_invitation())
                                .into_element(),
                            )
                            .child(
                                Button::tr("Stop sharing", "停止共享")
                                    .size(ControlSize::Md)
                                    .test_id("share-stop")
                                    .on_press(move || self.stop())
                                    .into_element(),
                            ),
                    ),
            )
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
                    text(move || tr("Share sessions", "共享会话"))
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
                                    Button::tr("Create invitation", "生成会话邀请")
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
                                    Button::tr("Stop sharing", "停止共享")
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
