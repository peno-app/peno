//! Mobile sharing UI. The daemon owns the relay host, pairing and session
//! dispatch; this window connects over local IPC for pairing controls and
//! status updates.

use super::{Button, ButtonTone, ControlSize, qr, settings_card};
use crate::{i18n::tr, state::Store, ui::sidebar::workspace_display_name};
use nsh_base::theme;
use nsh_core::LiveRegion;
use nsh_core::prelude::*;
use peno_daemon::local::{
    DesktopMessage, HostStatus, ServerMessage, connect_or_spawn_in, send_line,
};
use peno_link::Failure;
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
    Begin {
        address: String,
        workspace: String,
        workspace_name: String,
    },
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
    workspace: Signal<String>,
    pub(super) address: Signal<String>,
    ticket: Stored<String>,
    bridge: Stored<Option<mpsc::UnboundedSender<BridgeCommand>>>,
    started: Stored<bool>,
}

impl Share {
    pub(crate) fn new() -> Self {
        Self {
            owner: Owner::current(),
            phase: signal(Phase::Off),
            workspace: signal(String::new()),
            address: signal(peno_link::default_relay_url()),
            ticket: stored(String::new()),
            bridge: stored(None),
            started: stored(false),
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
        let Some(workspace) = store.active_workspace() else {
            return;
        };
        let workspace_path = workspace.path.get_untracked().to_string();
        let workspace_name = workspace_display_name(&workspace).to_string();
        self.workspace.set(workspace_name.clone());
        self.ticket.replace(String::new());
        self.ensure_bridge(store);
        let address = self.address.get_untracked();
        let sent = self.bridge.with(|sender| {
            sender.as_ref().is_some_and(|sender| {
                sender
                    .send(BridgeCommand::Begin {
                        address,
                        workspace: workspace_path,
                        workspace_name,
                    })
                    .is_ok()
            })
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
            self.workspace.set(String::new());
            self.phase.set(Phase::Off);
        }
    }

    fn apply_status(self, status: HostStatus) {
        match status {
            HostStatus::Off => {
                self.ticket.replace(String::new());
                self.workspace.set(String::new());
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
        let Some(ServerMessage::Welcome {
            saved_workspace,
            saved_workspace_name,
            saved_address,
        }) = welcome
        else {
            self.bridge_failed();
            return;
        };
        if let Some(name) = saved_workspace_name
            .as_ref()
            .filter(|name| !name.is_empty())
        {
            self.workspace.set(name.clone());
        }
        if let Some(address) = saved_address {
            self.address.set(address);
        }
        if let Some(path) = saved_workspace
            && let Some(workspace) = store.workspace_by_path(&path)
        {
            let name = saved_workspace_name
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| workspace_display_name(&workspace).to_string());
            self.workspace.set(name.clone());
            self.phase.set(Phase::Reconnecting);
            let _ = send_desktop(
                &mut writer,
                DesktopMessage::Attach {
                    workspace: path,
                    workspace_name: name,
                },
            )
            .await;
        }
        loop {
            tokio::select! {
                biased;
                command = commands.recv() => match command {
                    Some(BridgeCommand::Begin {
                        address,
                        workspace,
                        workspace_name,
                    }) => {
                        self.ticket.replace(String::new());
                        self.phase.set(Phase::Connecting);
                        if send_desktop(
                            &mut writer,
                            DesktopMessage::Begin {
                                address,
                                workspace,
                                workspace_name,
                            },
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
                "Enter a wss://host/v2/ws relay address, or turn on LAN access and leave it blank for LAN-only pairing.",
                "请填写 wss://主机/v2/ws 中继地址，或开启局域网访问后将地址留空以仅局域网配对。",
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
        when(
            move || matches!(self.phase.get(), Phase::Online | Phase::Reconnecting),
            move || {
                view()
                    .test_id("share-indicator")
                    .w_full()
                    .flex_none()
                    .h(px(44.0))
                    .px(px(16.0))
                    .flex_row()
                    .items_center()
                    .gap(px(12.0))
                    .border_t_1()
                    .border_t_color(move || theme().border.opacity(0.55))
                    .bg(move || theme().muted)
                    .child(
                        view()
                            .role(AccessibilityRole::Status)
                            .accessibility_live_region(|| LiveRegion::Polite)
                            .flex_1()
                            .min_w(px(0.0))
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                view()
                                    .flex_none()
                                    .w(px(8.0))
                                    .h(px(8.0))
                                    .rounded_full()
                                    .bg(move || {
                                        if self.phase.get() == Phase::Online {
                                            theme().primary
                                        } else {
                                            theme().muted_foreground
                                        }
                                    })
                                    .transition_colors(),
                            )
                            .child(
                                text(move || {
                                    if self.phase.get() == Phase::Online {
                                        tr("Sharing with phone", "正与手机共享")
                                    } else {
                                        tr("Reconnecting phone", "正在重连手机")
                                    }
                                })
                                .flex_none()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || theme().foreground),
                            )
                            .child(
                                text(move || self.workspace.get())
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .truncate()
                                    .text_size(px(13.0))
                                    .text_color(move || theme().muted_foreground),
                            ),
                    )
                    .child(
                        view().flex_none().child(
                            Button::tr("Disconnect", "断开并移除配对")
                                .size(ControlSize::Sm)
                                .test_id("share-disconnect")
                                .on_press(move || self.stop())
                                .into_element(),
                        ),
                    )
            },
        )
    }

    pub(super) fn card(self, store: Store) -> impl IntoElement {
        let available = move || {
            store
                .workspaces_signal()
                .with(|list| list.iter().any(|workspace| workspace.bot_owner.is_none()));
            store
                .active_workspace()
                .is_some_and(|workspace| workspace.bot_owner.is_none())
        };
        settings_card(
            view()
                .p(px(18.))
                .gap(px(12.))
                .child(
                    text(move || {
                        let name = if self.busy() {
                            self.workspace.get()
                        } else if let Some(w) = store.active_workspace() {
                            workspace_display_name(&w)
                        } else {
                            return tr(
                                "Open a folder on the desktop to share sessions.",
                                "请先在桌面端打开一个项目文件夹，再共享会话。",
                            );
                        };
                        format!("{} · {name}", tr("Share sessions", "共享会话"))
                    })
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate(),
                )
                .child(
                    text(move || self.status())
                        .test_id("share-status")
                        .text_size(px(13.))
                        .text_color(move || theme().muted_foreground),
                )
                .child(when(
                    move || matches!(
                        self.phase.get(),
                        Phase::Invite | Phase::Copied | Phase::CopyFailed
                    ),
                    move || qr::panel(
                        &self.ticket.get(),
                        "share-qr",
                        "Scan with your iPhone Camera. The phone opens the app and connects automatically.",
                        "用 iPhone 相机扫码，手机会自动打开 App 并连接。",
                    ),
                ))
                .child(when(
                    move || matches!(self.phase.get(), Phase::Verify(_)),
                    move || {
                        text(move || match self.phase.get() {
                            Phase::Verify(code) => code,
                            _ => String::new(),
                        })
                        .test_id("share-code")
                        .font_family("monospace")
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(24.))
                    },
                ))
                .child(
                    view()
                        .flex_row()
                        .gap(px(10.))
                        .child(when(
                            move || !self.busy() && available(),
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
                            move || {
                                matches!(
                                    self.phase.get(),
                                    Phase::Invite | Phase::Copied | Phase::CopyFailed
                                )
                            },
                            move || {
                                Button::tr("Copy session invitation", "复制会话邀请")
                                    .size(ControlSize::Md)
                                    .tone(ButtonTone::Primary)
                                    .test_id("share-copy")
                                    .on_press(move || {
                                        let ticket = self.ticket.get();
                                        if ticket.is_empty() {
                                            return;
                                        }
                                        self.phase.set(Phase::Copied);
                                        let owner = self.owner;
                                        owner.run(|| {
                                            spawn(async move {
                                                let outcome = set_clipboard_text(ticket).await;
                                                self.phase.set(
                                                    if outcome == ClipboardWrite::Failed {
                                                        Phase::CopyFailed
                                                    } else {
                                                        Phase::Copied
                                                    },
                                                );
                                            });
                                        });
                                    })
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
                        )),
                ),
        )
    }
}
