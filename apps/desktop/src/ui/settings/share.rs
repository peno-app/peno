//! A single user-authorized link. It belongs to the desktop window, not the Settings tab.
use super::{panel_button, settings_card};
use crate::{
    i18n::tr,
    state::{PersistedMobileLink, Store, WorkspaceId, mobile::SharedWorkspace},
    ui::sidebar::workspace_display_name,
};
use nsh_base::theme;
use nsh_core::prelude::*;
use relay_probe::{
    Failure,
    app::{Update, View},
    sessions::{self, Credentials},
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
    Reconnecting,
    Online,
    Failed(Failure),
}

enum ServeEnd {
    Stopped,
    WorkspaceGone,
    Failed(Failure),
}

fn is_permanent(failure: Failure) -> bool {
    matches!(
        failure,
        Failure::Address
            | Failure::Invitation
            | Failure::Mismatch
            | Failure::Protocol
            | Failure::Cancelled
    )
}

fn next_retry(current: Duration) -> Duration {
    (current * 2).min(Duration::from_secs(4))
}

fn pending_approval(store: Store, workspace: WorkspaceId) -> Option<String> {
    let workspace = store.workspace_by_id(workspace)?;
    workspace.sessions.with_untracked(|entries| {
        entries.iter().find_map(|entry| {
            entry
                .model
                .permission
                .with_untracked(|pending| pending.as_ref().map(|pending| pending.request_id.clone()))
        })
    })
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
    link: Stored<Option<Credentials>>,
    auto_started: Stored<bool>,
}

impl Share {
    pub(crate) fn new(store: Store) -> Self {
        let saved = store.saved_mobile_link();
        let address = saved
            .as_ref()
            .map(|saved| saved.credentials.url.clone())
            .unwrap_or_else(|| relay_probe::DEFAULT_URL.to_owned());
        let workspace = saved
            .as_ref()
            .and_then(|saved| store.workspace_by_path(&saved.workspace))
            .map(|workspace| workspace_display_name(&workspace).to_string())
            .unwrap_or_default();
        let phase = if saved.is_some() {
            Phase::Reconnecting
        } else {
            Phase::Off
        };
        Self {
            owner: Owner::current(),
            phase: signal(phase),
            workspace: signal(workspace),
            address: signal(address),
            ticket: stored(String::new()),
            approval: stored(None),
            cancel: stored(None),
            link: stored(saved.map(|saved| saved.credentials)),
            auto_started: stored(false),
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

    pub(crate) fn auto_resume(self, store: Store) {
        if self.auto_started.replace(true) {
            return;
        }
        let Some(saved) = store.saved_mobile_link() else {
            return;
        };
        let Some(workspace) = store.workspace_by_path(&saved.workspace) else {
            store.save_mobile_link(None);
            self.link.replace(None);
            self.workspace.set(String::new());
            self.phase.set(Phase::Off);
            return;
        };
        self.link.replace(Some(saved.credentials.clone()));
        self.workspace
            .set(workspace_display_name(&workspace).to_string());
        self.address.set(saved.credentials.url.clone());
        self.phase.set(Phase::Reconnecting);
        let (tx, rx) = oneshot::channel();
        self.cancel.replace(Some(tx));
        let workspace_id = workspace.id;
        let credentials = saved.credentials;
        self.owner.run(|| {
            spawn(async move {
                let mut stop = rx;
                self.drive(store, None, credentials, workspace_id, &mut stop)
                    .await;
            });
        });
    }

    fn start(self, store: Store) {
        if self.busy() || self.link.with(|link| link.is_some()) {
            return;
        }
        let Some(workspace) = store.active_workspace() else {
            return;
        };
        let workspace_id = workspace.id;
        let workspace_path = workspace.path.get_untracked().to_string();
        let workspace_name = workspace_display_name(&workspace).to_string();
        self.workspace.set(workspace_name);
        let address = self.address.get_untracked();
        let (tx, rx) = oneshot::channel();
        self.cancel.replace(Some(tx));
        self.ticket.replace(String::new());
        self.approval.replace(None);
        self.phase.set(Phase::Connecting);
        self.owner.run(|| {
            spawn(async move {
                let mut stop = rx;
                let paired = tokio::select! {
                    biased;
                    _ = &mut stop => None,
                    pair = sessions::host_pair(
                        &address,
                        |ticket| {
                            self.ticket.replace(ticket);
                            self.phase.set(Phase::Invite);
                        },
                        |code, tx| {
                            self.ticket.replace(String::new());
                            self.approval.replace(Some(tx));
                            self.phase.set(Phase::Verify(code));
                        },
                    ) => Some(pair),
                };
                let Some(paired) = paired else {
                    self.stop_and_clear(store, None).await;
                    return;
                };
                let (link, credentials) = match paired {
                    Ok(pair) => pair,
                    Err(Failure::Cancelled) => {
                        self.stop_and_clear(store, None).await;
                        return;
                    }
                    Err(err) => {
                        self.expire(store, err);
                        return;
                    }
                };
                self.link.replace(Some(credentials.clone()));
                self.ticket.replace(String::new());
                self.approval.replace(None);
                store.save_mobile_link(Some(PersistedMobileLink {
                    workspace: workspace_path.clone(),
                    credentials: credentials.clone(),
                }));
                self.phase.set(Phase::Online);
                self.drive(store, Some(link), credentials, workspace_id, &mut stop)
                    .await;
            });
        });
    }

    async fn drive(
        self,
        store: Store,
        initial: Option<sessions::Host>,
        credentials: Credentials,
        workspace: WorkspaceId,
        stop: &mut oneshot::Receiver<()>,
    ) {
        let mut pending = initial;
        let mut shared = SharedWorkspace::new(workspace);
        let mut retry = Duration::from_millis(500);
        let mut last_pushed: Option<String> = None;
        loop {
            let mut link = match pending.take() {
                Some(link) => link,
                None => {
                    let resumed = tokio::select! {
                        biased;
                        _ = &mut *stop => {
                            self.stop_and_clear(store, Some(&credentials)).await;
                            return;
                        }
                        resumed = sessions::host_resume(&credentials) => resumed,
                    };
                    match resumed {
                        Ok(link) => link,
                        Err(err) if is_permanent(err) => {
                            self.expire(store, err);
                            return;
                        }
                        Err(_) => {
                            self.phase.set(Phase::Reconnecting);
                            if !self
                                .wait_retry(
                                    store,
                                    workspace,
                                    &credentials,
                                    retry,
                                    &mut last_pushed,
                                    stop,
                                )
                                .await
                            {
                                self.stop_and_clear(store, Some(&credentials)).await;
                                return;
                            }
                            retry = next_retry(retry);
                            continue;
                        }
                    }
                }
            };
            self.phase.set(Phase::Online);
            retry = Duration::from_millis(500);
            match self
                .serve(store, &mut link, &mut shared, workspace, stop)
                .await
            {
                ServeEnd::Stopped | ServeEnd::WorkspaceGone => {
                    let _ = tokio::time::timeout(Duration::from_secs(1), link.revoke()).await;
                    self.stop_and_clear(store, None).await;
                    return;
                }
                ServeEnd::Failed(err) if is_permanent(err) => {
                    let _ = tokio::time::timeout(Duration::from_secs(1), link.revoke()).await;
                    self.expire(store, err);
                    return;
                }
                ServeEnd::Failed(_) => {
                    self.phase.set(Phase::Reconnecting);
                    self.ticket.replace(String::new());
                    self.approval.replace(None);
                    drop(link);
                    if !self
                        .wait_retry(
                            store,
                            workspace,
                            &credentials,
                            retry,
                            &mut last_pushed,
                            stop,
                        )
                        .await
                    {
                        self.stop_and_clear(store, Some(&credentials)).await;
                        return;
                    }
                    retry = next_retry(retry);
                }
            }
        }
    }

    async fn serve(
        self,
        store: Store,
        link: &mut sessions::Host,
        shared: &mut SharedWorkspace,
        workspace: WorkspaceId,
        stop: &mut oneshot::Receiver<()>,
    ) -> ServeEnd {
        let mut last_id = 0;
        let mut last_view: Option<View> = None;
        let mut ticker = tokio::time::interval(Duration::from_millis(160));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            let request = tokio::select! {
                biased;
                _ = &mut *stop => return ServeEnd::Stopped,
                q = link.recv() => Some(q),
                _ = ticker.tick() => None,
            };
            if store.workspace_by_id(workspace).is_none() {
                return ServeEnd::WorkspaceGone;
            }
            let update = match request {
                Some(Err(err)) => return ServeEnd::Failed(err),
                Some(Ok(q)) => {
                    // One ordered stream, no retries across links. Never execute an id twice.
                    if q.id <= last_id {
                        return ServeEnd::Failed(Failure::Protocol);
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
            if let Err(err) = link.send(&update).await {
                return ServeEnd::Failed(err);
            }
            if update.reply == 0
                || matches!(
                    update.view,
                    View::Sessions { .. } | View::Conversation { .. }
                )
            {
                last_view = Some(update.view);
            }
        }
    }

    async fn wait_retry(
        self,
        store: Store,
        workspace: WorkspaceId,
        credentials: &Credentials,
        delay: Duration,
        last_pushed: &mut Option<String>,
        stop: &mut oneshot::Receiver<()>,
    ) -> bool {
        let deadline = tokio::time::Instant::now() + delay;
        loop {
            if let Some(request_id) = pending_approval(store, workspace)
                && last_pushed.as_ref() != Some(&request_id)
            {
                let pushed = tokio::select! {
                    biased;
                    _ = &mut *stop => return false,
                    result = tokio::time::timeout(
                        Duration::from_secs(2),
                        sessions::host_push(credentials),
                    ) => result,
                };
                let _ = pushed;
                *last_pushed = Some(request_id);
            }
            let now = tokio::time::Instant::now();
            if now >= deadline {
                return true;
            }
            let step = (deadline - now).min(Duration::from_millis(250));
            tokio::select! {
                biased;
                _ = &mut *stop => return false,
                _ = tokio::time::sleep(step) => {}
            }
        }
    }

    async fn stop_and_clear(self, store: Store, credentials: Option<&Credentials>) {
        self.ticket.replace(String::new());
        self.approval.replace(None);
        self.cancel.replace(None);
        self.link.replace(None);
        self.workspace.set(String::new());
        self.phase.set(Phase::Off);
        store.save_mobile_link(None);
        if let Some(credentials) = credentials {
            let _ = tokio::time::timeout(
                Duration::from_secs(2),
                sessions::revoke_host_credentials(credentials),
            )
            .await;
        }
    }

    fn expire(self, store: Store, err: Failure) {
        self.ticket.replace(String::new());
        self.approval.replace(None);
        self.cancel.replace(None);
        self.link.replace(None);
        self.workspace.set(String::new());
        self.phase.set(Phase::Failed(err));
        store.save_mobile_link(None);
    }

    fn status(self) -> String {
        match self.phase.get() {
            Phase::Off => tr(
                "Pair once with a private invitation. The phone reconnects automatically afterwards.",
                "使用私密邀请配对一次，之后手机会自动重连。工具请求可在手机或桌面审批。",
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
            Phase::Failed(_) => tr(
                "Connection failed. Check the relay and create a new invitation.",
                "连接失败，请检查中继后重新生成邀请。",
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
                            move || !self.busy() && available() && self.link.with(|link| link.is_none()),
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
