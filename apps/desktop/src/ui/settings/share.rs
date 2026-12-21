//! A single user-authorized link. It belongs to the desktop window, not the Settings tab.
use super::{panel_button, settings_card};
use crate::{
    i18n::tr,
    state::{Store, WorkspaceId, mobile::SharedWorkspace},
    ui::sidebar::workspace_display_name,
};
use nsh_base::theme;
use nsh_core::prelude::*;
use relay_probe::{
    Failure,
    app::{Update, View},
    sessions,
};
use std::time::Duration;
use tokio::sync::oneshot;

#[derive(Clone, PartialEq)]
enum Phase {
    Off,
    Connecting,
    Invite,
    Copied,
    CopyFailed,
    Verify(String),
    Confirmed,
    Online,
    Failed(Failure),
}

#[derive(Clone, Copy)]
pub(crate) struct Share {
    owner: Owner,
    phase: Signal<Phase>,
    workspace: Signal<String>,
    pub(super) address: Signal<String>,
    ticket: Stored<String>,
    approval: Stored<Option<oneshot::Sender<()>>>,
    cancel: Stored<Option<oneshot::Sender<()>>>,
}

impl Share {
    pub(crate) fn new() -> Self {
        Self {
            owner: Owner::current(),
            phase: signal(Phase::Off),
            workspace: signal(String::new()),
            address: signal(relay_probe::DEFAULT_URL.to_owned()),
            ticket: stored(String::new()),
            approval: stored(None),
            cancel: stored(None),
        }
    }

    pub(super) fn busy(self) -> bool {
        !matches!(self.phase.get(), Phase::Off | Phase::Failed(_))
    }

    fn stop(self) {
        if let Some(tx) = self.cancel.replace(None) {
            let _ = tx.send(());
        }
    }

    fn start(self, store: Store) {
        let Some(workspace) = store.active_workspace() else {
            return;
        };
        if self.busy() {
            return;
        }
        self.workspace.set(workspace_display_name(&workspace));
        let (tx, rx) = oneshot::channel();
        self.cancel.replace(Some(tx));
        self.phase.set(Phase::Connecting);
        let address = self.address.get_untracked();
        self.owner.run(|| {
            spawn(async move {
                let result = tokio::select! {
                    biased;
                    _ = rx => Ok(()),
                    result = self.serve(store, workspace.id, &address) => result,
                };
                self.ticket.replace(String::new());
                self.approval.replace(None);
                self.cancel.replace(None);
                self.phase.set(match result {
                    Ok(()) | Err(Failure::Cancelled) => Phase::Off,
                    Err(err) => Phase::Failed(err),
                });
            });
        });
    }

    async fn serve(
        self,
        store: Store,
        workspace: WorkspaceId,
        address: &str,
    ) -> Result<(), Failure> {
        let mut link = sessions::host(
            address,
            |ticket| {
                self.ticket.replace(ticket);
                self.phase.set(Phase::Invite);
            },
            |code, tx| {
                self.ticket.replace(String::new());
                self.approval.replace(Some(tx));
                self.phase.set(Phase::Verify(code));
            },
        )
        .await?;
        self.phase.set(Phase::Online);
        let mut shared = SharedWorkspace::new(workspace);
        let mut last_id = 0;
        let mut last_view = None;
        let mut ticker = tokio::time::interval(Duration::from_millis(160));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            let request = tokio::select! {
                q = link.recv() => Some(q?),
                _ = ticker.tick() => None,
            };
            if store.workspace_by_id(workspace).is_none() {
                return Ok(());
            }
            let update = match request {
                Some(q) => {
                    // One ordered stream, no retries across links. Never execute an id twice.
                    if q.id <= last_id {
                        return Err(Failure::Protocol);
                    }
                    last_id = q.id;
                    Update {
                        reply: q.id,
                        view: shared.dispatch(store, q.command),
                    }
                }
                None => {
                    let view = shared.snapshot(store);
                    if last_view.as_ref() == Some(&view) {
                        continue;
                    }
                    Update { reply: 0, view }
                }
            };
            link.send(&update).await?;
            if update.reply == 0 || !matches!(update.view, View::Error { .. }) {
                last_view = Some(update.view);
            }
        }
    }

    fn status(self) -> String {
        match self.phase.get() {
            Phase::Off => tr(
                "Only share with your phone. It can read chats and send prompts. Approve tools here on the desktop.",
                "仅与自己的手机共享。手机可查看会话和发送消息，工具请求仍在桌面审批。",
            ),
            Phase::Connecting => tr("Connecting to relay…", "正在连接中继…"),
            Phase::Invite => tr(
                "Paste this private invitation into Connect desktop on your phone within 5 minutes.",
                "请在 5 分钟内将私密邀请粘贴到手机「连接桌面」。请勿转发。",
            ),
            Phase::Copied => tr(
                "Session invitation copied. Paste it on your phone and tap Connect.",
                "已复制会话邀请。请在手机端粘贴，点击「连接」。",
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
            Phase::Online => tr(
                "Phone connected. You can close Settings. Keep the desktop app running.",
                "手机已连接。可以关闭设置，请保持桌面应用运行。",
            ),
            Phase::Failed(Failure::Address) => tr(
                "Use wss://host/v1/ws, or ws:// for local testing only.",
                "请使用 wss://主机/v1/ws，ws:// 仅限本机调试。",
            ),
            Phase::Failed(Failure::Timeout | Failure::Invitation) => tr(
                "Invitation expired. Create another invitation.",
                "邀请已过期，请重新生成。",
            ),
            Phase::Failed(Failure::Mismatch | Failure::Protocol) => tr(
                "Verification failed. Generate a new invitation on a trusted relay.",
                "连接验证失败，请使用可信中继重新生成邀请。",
            ),
            Phase::Failed(Failure::RateLimited) => tr(
                "Rate limited. Retry in one minute.",
                "中继已限流，请一分钟后重试。",
            ),
            Phase::Failed(_) => tr(
                "Disconnected. Check the relay and create a new invitation.",
                "连接已断开，请检查中继并重新生成邀请。",
            ),
        }
    }

    pub(crate) fn indicator(self) -> impl IntoElement {
        when(
            move || self.phase.get() == Phase::Online,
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
                            format!(
                                "{} · {}",
                                tr("Sharing with phone", "正与手机共享"),
                                self.workspace.get()
                            )
                        })
                        .truncate()
                        .text_size(px(13.)),
                    )
                    .child(panel_button(
                        "Disconnect",
                        "断开连接",
                        "share-disconnect",
                        false,
                        move || self.stop(),
                    ))
            },
        )
    }

    pub(super) fn card(self, store: Store) -> impl IntoElement {
        let available = move || {
            store.workspaces_signal().with(Vec::len);
            store.active_workspace().is_some()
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
                                            })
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
                                    move || {
                                        if let Some(tx) = self.approval.replace(None) {
                                            self.phase.set(Phase::Confirmed);
                                            let _ = tx.send(());
                                        }
                                    },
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
