use super::*;

async fn send_desktop(writer: &mut OwnedWriteHalf, message: DesktopMessage) -> std::io::Result<()> {
    send_line(writer, &message).await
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

    pub(in crate::ui) fn selected_address(self) -> String {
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

    pub(in crate::ui) fn select_relay(self, selection: RelaySelection) {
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

    pub(in crate::ui) fn save_relay_line(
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

    pub(in crate::ui) fn remove_relay_line(self, id: &str) {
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

    pub(in crate::ui) fn default_device_name(self) -> String {
        self.host_info
            .with(|info| info.computer_name.clone())
            .unwrap_or_else(|| tr("This computer", "这台电脑"))
    }

    pub(in crate::ui) fn display_device_name(self) -> String {
        self.device_name
            .with(|name| name.clone())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| self.default_device_name())
    }

    pub(in crate::ui) fn set_device_name(self, raw: &str) {
        let default_name = self
            .host_info
            .with_untracked(|info| info.computer_name.clone());
        let next = crate::state::normalize_device_name_text(raw)
            .filter(|name| default_name.as_deref() != Some(name.as_str()));
        if self.device_name.with_untracked(|current| current != &next) {
            self.device_name.set(next);
            self.persist_settings();
            let name = self.device_name.with_untracked(|name| name.clone());
            let _ = self.bridge.with(|sender| {
                sender
                    .as_ref()
                    .is_some_and(|sender| sender.send(BridgeCommand::SetHostName { name }).is_ok())
            });
        }
    }

    pub(in crate::ui) fn device_status_label(self) -> String {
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

    pub(in crate::ui) fn busy(self) -> bool {
        !matches!(self.phase.get(), Phase::Off | Phase::Failed(_))
    }

    fn ensure_bridge(self, store: Store) {
        if !self.ticker_started.replace(true) {
            let owner = self.owner;
            owner.run(|| {
                spawn(async move {
                    let mut ticker = tokio::time::interval(Duration::from_secs(5));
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
        if std::env::var_os("NSH_PENO_NO_STATE").is_some() || crate::state::under_test_runner() {
            return;
        }
        self.ensure_bridge(store);
    }

    pub(in crate::ui) fn start(self, store: Store) {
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

    pub(in crate::ui) fn confirm(self) {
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

    pub(in crate::ui) fn stop(self) {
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

    pub(in crate::ui) fn disconnect_device(self, link_id: u64) {
        let _ = self.bridge.with(|sender| {
            sender
                .as_ref()
                .is_some_and(|sender| sender.send(BridgeCommand::ForgetDevice { link_id }).is_ok())
        });
    }

    pub(in crate::ui) fn confirm_disconnect_device(
        self,
        link_id: u64,
        pairing_id: String,
        name: String,
    ) {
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

    pub(in crate::ui) fn set_alias(self, link_id: u64, raw: &str) {
        let alias = crate::state::normalize_device_name_text(raw);
        let _ = self.bridge.with(|sender| {
            sender.as_ref().is_some_and(|sender| {
                sender
                    .send(BridgeCommand::SetAlias { link_id, alias })
                    .is_ok()
            })
        });
    }

    pub(in crate::ui) fn retry_device(self, link_id: u64) {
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
        let host_name = self.device_name.with_untracked(|name| name.clone());
        if send_desktop(&mut writer, DesktopMessage::SetHostName { name: host_name })
            .await
            .is_err()
        {
            self.bridge_failed();
            return;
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
                    Some(BridgeCommand::SetHostName { name }) => {
                        if send_desktop(&mut writer, DesktopMessage::SetHostName { name })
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

    pub(in crate::ui) fn status(self, store: Store) -> String {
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

    pub(in crate::ui) fn scan_phase(self) -> bool {
        matches!(
            self.phase.get(),
            Phase::Invite | Phase::Copied | Phase::CopyFailed
        )
    }

    pub(in crate::ui) fn copy_invitation(self) {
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
}
