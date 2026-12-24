//! Mobile sharing UI. The relay host and saved pairing live in `peno-daemon`;
//! this window connects over local IPC and bridges workspace commands.
use super::{panel_button, qr, settings_card};
use crate::{
    i18n::tr,
    state::{Store, mobile::SharedWorkspace},
    ui::sidebar::workspace_display_name,
};
use peno_daemon::local::{
    DesktopMessage, HostStatus, ServerMessage, connect_or_spawn, has_saved_link, send_line,
};
use nsh_base::theme;
use nsh_core::prelude::*;
use peno_relay_probe::{
    Failure,
    app::{Problem, View},
};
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
    SwitchWorkspace {
        workspace: String,
        workspace_name: String,
    },
    Confirm,
    Forget,
}

struct Attached {
    path: String,
    shared: SharedWorkspace,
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
            address: signal(peno_relay_probe::default_url()),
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
        if has_saved_link() {
            self.ensure_bridge(store);
        }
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
        let (stream, token) = match connect_or_spawn().await {
            Ok(found) => found,
            Err(_) => {
                self.bridge.replace(None);
                self.started.replace(false);
                self.phase.set(Phase::Failed(Failure::Transport));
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
        let mut attached = None;
        if let (Some(path), Some(name)) = (saved_workspace, saved_workspace_name)
            && let Some(workspace) = store.workspace_by_path(&path)
        {
            let name = if name.is_empty() {
                workspace_display_name(&workspace).to_string()
            } else {
                name
            };
            self.workspace.set(name.clone());
            if let Some(address) = saved_address {
                self.address.set(address);
            }
            self.phase.set(Phase::Reconnecting);
            attached = Some(Attached {
                path: path.clone(),
                shared: SharedWorkspace::new(workspace.id),
            });
            if send_desktop(
                &mut writer,
                DesktopMessage::Attach {
                    workspace: path,
                    workspace_name: name,
                },
            )
            .await
            .is_err()
            {
                self.bridge_failed();
                return;
            }
        }
        let mut ticker = tokio::time::interval(Duration::from_millis(160));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                biased;
                command = commands.recv() => match command {
                    Some(BridgeCommand::Begin { address, workspace, workspace_name }) => {
                        if let Some(found) = store.workspace_by_path(&workspace) {
                            attached = Some(Attached {
                                path: workspace.clone(),
                                shared: SharedWorkspace::new(found.id),
                            });
                        }
                        self.ticket.replace(String::new());
                        self.phase.set(Phase::Connecting);
                        if send_desktop(
                            &mut writer,
                            DesktopMessage::Begin { address, workspace, workspace_name },
                        )
                        .await
                        .is_err()
                        {
                            break;
                        }
                    }
                    Some(BridgeCommand::SwitchWorkspace { workspace, workspace_name }) => {
                        if store.workspace_by_path(&workspace).is_some() {
                            if let Some(attached) = &attached {
                                attached.shared.clear_incoming_attachments();
                            }
                            if let Some(found) = store.workspace_by_path(&workspace) {
                                attached = Some(Attached {
                                    path: workspace.clone(),
                                    shared: SharedWorkspace::new(found.id),
                                });
                            }
                            self.workspace.set(workspace_name.clone());
                            self.phase.set(Phase::Online);
                            if send_desktop(
                                &mut writer,
                                DesktopMessage::Switch {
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
                        attached = None;
                    }
                    None => break,
                },
                line = lines.next_line() => match line {
                    Ok(Some(line)) => match serde_json::from_str::<ServerMessage>(&line) {
                        Ok(ServerMessage::Welcome { .. }) => {}
                        Ok(ServerMessage::Status { status }) => {
                            if matches!(status, HostStatus::Off | HostStatus::Failed { .. }) {
                                attached = None;
                            }
                            if status == HostStatus::Reconnecting && let Some(attached) = &attached {
                                attached.shared.clear_incoming_attachments();
                            }
                            self.apply_status(status);
                        }
                        Ok(ServerMessage::Invitation { ticket }) => {
                            self.ticket.replace(ticket);
                            self.phase.set(Phase::Invite);
                        }
                        Ok(ServerMessage::Verify { code }) => {
                            self.ticket.replace(String::new());
                            self.phase.set(Phase::Verify(code));
                        }
                        Ok(ServerMessage::AttachmentStart { meta, total }) => {
                            if let Some(attached) = &attached {
                                let frame = peno_relay_probe::app::PhoneFrame::AttachmentStart { meta, total };
                                if attached.shared.receive_phone_frame(frame).is_err() {
                                    attached.shared.clear_incoming_attachments();
                                }
                            }
                        }
                        Ok(ServerMessage::AttachmentChunk { id, index, total, data }) => {
                            if let Some(attached) = &attached {
                                let frame = peno_relay_probe::app::PhoneFrame::AttachmentChunk { id, index, total, data };
                                if attached.shared.receive_phone_frame(frame).is_err() {
                                    attached.shared.clear_incoming_attachments();
                                }
                            }
                        }
                        Ok(ServerMessage::Request { id, command }) => {
                            if let peno_relay_probe::app::Command::SelectWorkspace { workspace } = &command {
                                let view = match store.workspace_by_id(*workspace) {
                                    Some(target) => {
                                        let workspace_path = target.path.get_untracked().to_string();
                                        let workspace_name = workspace_display_name(&target).to_string();
                                        if let Some(attached) = &attached {
                                            attached.shared.clear_incoming_attachments();
                                        }
                                        let sent = self.bridge.with(|sender| {
                                            sender.as_ref().is_some_and(|sender| {
                                                sender
                                                    .send(BridgeCommand::SwitchWorkspace {
                                                        workspace: workspace_path.clone(),
                                                        workspace_name: workspace_name.clone(),
                                                    })
                                                    .is_ok()
                                            })
                                        });
                                        if !sent {
                                            View::Error { reason: Problem::Unavailable }
                                        } else {
                                            attached = Some(Attached {
                                                path: workspace_path,
                                                shared: SharedWorkspace::new(target.id),
                                            });
                                            self.workspace.set(workspace_name);
                                            self.phase.set(Phase::Online);
                                            attached
                                                .as_ref()
                                                .map(|attached| attached.shared.snapshot(store))
                                                .unwrap_or(View::Error { reason: Problem::Missing })
                                        }
                                    }
                                    None => View::Error { reason: Problem::Missing },
                                };
                                if send_desktop(&mut writer, DesktopMessage::Reply { id, view })
                                    .await
                                    .is_err()
                                {
                                    break;
                                }
                                continue;
                            }
                            let view = match &mut attached {
                                Some(attached) => attached.shared.dispatch(store, command),
                                None => View::Error { reason: Problem::Missing },
                            };
                            if send_desktop(&mut writer, DesktopMessage::Reply { id, view })
                                .await
                                .is_err()
                            {
                                break;
                            }
                        }
                        Err(_) => break,
                    },
                    _ => break,
                },
                _ = ticker.tick(), if attached.is_some() => {
                    if let Some(attached) = &attached
                        && store.workspace_by_path(&attached.path).is_some()
                    {
                        let view = attached.shared.snapshot(store);
                        if send_desktop(&mut writer, DesktopMessage::Snapshot { view })
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            }
        }
        self.bridge_failed();
    }

    fn bridge_failed(self) {
        self.bridge.replace(None);
        self.started.replace(false);
        self.ticket.replace(String::new());
        self.phase.set(Phase::Failed(Failure::Transport));
    }

    fn status(self) -> String {
        match self.phase.get() {
            Phase::Off => tr(
                "Pair once with a private invitation. The phone reconnects automatically afterwards.",
                "使用私密邀请配对一次，之后手机会自动重连。",
            ),
            Phase::Connecting => tr("Connecting to relay…", "正在连接中继…"),
            Phase::Invite => tr(
                "Scan this QR code with your iPhone Camera, or paste the private invitation into Connect desktop within 5 minutes. Do not forward.",
                "请在 5 分钟内用 iPhone 相机扫描二维码，或将私密邀请粘贴到手机「连接桌面」。请勿转发。",
            ),
            Phase::Copied => tr(
                "Session invitation copied. Scan the QR code or paste it on your phone and tap Connect.",
                "已复制会话邀请。请扫码或在手机端粘贴，点击「连接」。",
            ),
            Phase::CopyFailed => tr(
                "Clipboard access was blocked. Select and copy the chat1:… invitation manually.",
                "读取剪贴板被系统拦截。请手动选择并复制 chat1:… 会话邀请。",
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
                "Phone paired. You can close Settings. Keep the desktop app running.",
                "手机已配对。可以关闭设置，请保持桌面应用运行。",
            ),
            Phase::Failed(Failure::Address) => tr(
                "Use wss://host/v1/ws, or ws:// for local testing only.",
                "请使用 wss://主机/v1/ws，ws:// 仅限本机调试。",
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
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .gap(px(16.))
                    .py(px(5.))
                    .bg(move || theme().primary.opacity(0.08))
                    .child(
                        text(move || {
                            let label = if self.phase.get() == Phase::Online {
                                tr("Sharing with phone", "正与手机共享")
                            } else {
                                tr("Reconnecting phone", "正在重连手机")
                            };
                            format!("{label} · {}", self.workspace.get())
                        })
                        .truncate()
                        .text_size(px(13.)),
                    )
                    .child(panel_button(
                        "Disconnect",
                        "断开并移除配对",
                        "share-disconnect",
                        false,
                        move || self.stop(),
                    ))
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
                        &self.address.get(),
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
                                panel_button(
                                    "Create invitation",
                                    "生成会话邀请",
                                    "share-start",
                                    true,
                                    move || self.start(store),
                                )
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
                                panel_button(
                                    "Copy session invitation",
                                    "复制会话邀请",
                                    "share-copy",
                                    true,
                                    move || {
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
                                    },
                                )
                            },
                        ))
                        .child(when(
                            move || matches!(self.phase.get(), Phase::Verify(_)),
                            move || {
                                panel_button(
                                    "Codes match · Allow",
                                    "验证码一致，允许访问",
                                    "share-allow",
                                    true,
                                    move || self.confirm(),
                                )
                            },
                        ))
                        .child(when(
                            move || self.busy(),
                            move || {
                                panel_button(
                                    "Stop sharing",
                                    "停止共享",
                                    "share-stop",
                                    false,
                                    move || self.stop(),
                                )
                            },
                        )),
                ),
        )
    }
}
