//! Foreground session client. The desktop owns session identity, prompts and history.
use super::*;
use crate::i18n::{
    delete_session_message, link_error, reconnect_progress, reconnect_reason, request_error,
    resume_error, status_label, thinking_label, tool_status_label,
};
use nsh_base::text_view::{MarkdownOptions, TextViewCodeAction};
use nsh_base::{
    AlertDialogInput, MenuPresentation, SelectEntry, SelectItem, SheetEvent, alert_dialog,
    collapsible, menu, menu_item, menu_separator, select, sheet,
};
use nsh_core::element::desktop::MenuItem;
use nsh_core::element::header::HeaderItem;
use nsh_core::notifications::{Notification, NotificationPermission};
use nsh_core::storage::Storage;
use probe::{
    app::{
        AgentOption, Capabilities, Command, Decision, Interaction, MAX_PROMPT_BYTES,
        Message, ModelOption, NoticeTone, Problem, Query, Session, SessionControls, Status,
        ToolStatus, Update, View,
    },
    sessions::{self, Credentials},
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use tokio::sync::{Notify, mpsc};

const LINK_KEY: &str = "session_link_v1";
const PUSH_TOKEN_KEY: &str = "push_token_v1";
const DRAFTS_KEY: &str = "drafts_v1";
const DIAG_KEY: &str = "reconnect_diag_v1";
const MAX_DIAG_ENTRIES: usize = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum DiagEvent {
    ResumeStarted,
    ConnectStarted,
    AttemptFailed(Failure),
    ConnectionLost(Failure),
    Connected,
    RetryNow,
}

impl DiagEvent {
    fn describe(self) -> String {
        match self {
            Self::ResumeStarted => {
                tr("Reconnecting with saved pairing", "使用已保存配对开始重连").to_owned()
            }
            Self::ConnectStarted => tr("Pairing with desktop", "开始与桌面端配对").to_owned(),
            Self::AttemptFailed(error) => format!(
                "{} · {}",
                tr("Attempt failed", "重连失败"),
                reconnect_reason(error, false)
            ),
            Self::ConnectionLost(error) => format!(
                "{} · {}",
                tr("Connection lost", "连接断开"),
                reconnect_reason(error, true)
            ),
            Self::Connected => tr("Connected to desktop", "已连接桌面端").to_owned(),
            Self::RetryNow => tr("Retry requested", "手动重试").to_owned(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct DiagEntry {
    time: String,
    event: DiagEvent,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ReconnectState {
    attempt: u32,
    last_error: Option<Failure>,
    dropped: bool,
    retry_ms: u64,
}

impl ReconnectState {
    fn initial() -> Self {
        Self {
            attempt: 0,
            last_error: None,
            dropped: false,
            retry_ms: 0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RetryWake {
    Stop,
    Wake,
    Now,
}

fn load_link() -> Option<Credentials> {
    Storage::get_item(LINK_KEY).and_then(|text| serde_json::from_str(&text).ok())
}

fn save_link(credentials: &Credentials) {
    if let Ok(text) = serde_json::to_string(credentials) {
        let _ = Storage::set_item(LINK_KEY, text);
    }
}

fn forget_link() {
    Storage::remove_item(LINK_KEY);
}

fn load_push_token() -> String {
    Storage::get_item(PUSH_TOKEN_KEY).unwrap_or_default()
}

fn save_push_token(token: &str) {
    let _ = Storage::set_item(PUSH_TOKEN_KEY, token);
}

fn load_drafts() -> HashMap<u64, String> {
    Storage::get_item(DRAFTS_KEY)
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_drafts(drafts: &HashMap<u64, String>) {
    if let Ok(text) = serde_json::to_string(drafts) {
        let _ = Storage::set_item(DRAFTS_KEY, text);
    }
}

fn load_diag() -> Vec<DiagEntry> {
    Storage::get_item(DIAG_KEY)
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_diag(entries: &[DiagEntry]) {
    if let Ok(text) = serde_json::to_string(entries) {
        let _ = Storage::set_item(DIAG_KEY, text);
    }
}

fn empty_controls() -> SessionControls {
    SessionControls {
        model: None,
        models: Vec::new(),
        effort: None,
        effort_options: Vec::new(),
        allow_default_effort: false,
        permission_mode: String::new(),
        permission_modes: Vec::new(),
    }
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

enum ServeEnd {
    Stopped,
    Failed(Failure),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MessageKind {
    User,
    Assistant,
    Thinking,
    Tool,
    Notice,
}

impl MessageKind {
    fn of(message: &Message) -> Self {
        match message {
            Message::User { .. } => Self::User,
            Message::Assistant { .. } => Self::Assistant,
            Message::Thinking { .. } => Self::Thinking,
            Message::Tool { .. } => Self::Tool,
            Message::Notice { .. } => Self::Notice,
        }
    }
}

fn message_id(message: &Message) -> u64 {
    match message {
        Message::User { id, .. }
        | Message::Assistant { id, .. }
        | Message::Thinking { id, .. }
        | Message::Tool { id, .. }
        | Message::Notice { id, .. } => *id,
    }
}

fn merge_messages(older: Vec<Message>, newer: Vec<Message>) -> Vec<Message> {
    let mut merged = BTreeMap::new();
    for message in older.into_iter().chain(newer) {
        merged.insert(message_id(&message), message);
    }
    merged.into_values().collect()
}

#[derive(Clone, PartialEq)]
enum Phase {
    Offline,
    Connecting,
    Reconnecting,
    Verify(String),
    Waiting,
    Online,
}

#[derive(Clone, Copy)]
pub(super) struct Chat {
    owner: Owner,
    address: Signal<String>,
    routes: Signal<Vec<Route>>,
    invitation: Signal<String>,
    phase: Signal<Phase>,
    cancel: Stored<Option<oneshot::Sender<()>>>,
    approval: Stored<Option<oneshot::Sender<()>>>,
    commands: Stored<Option<mpsc::Sender<Command>>>,
    workspace: Signal<String>,
    agent: Signal<Option<String>>,
    sessions: Signal<Vec<Session>>,
    current: Signal<Option<Session>>,
    messages: Signal<Vec<Message>>,
    expanded: Signal<HashSet<u64>>,
    reconnect: Signal<Option<ReconnectState>>,
    diag: Signal<Vec<DiagEntry>>,
    diag_open: Signal<bool>,
    diag_copied: Signal<bool>,
    interaction: Signal<Option<Interaction>>,
    capabilities: Signal<Capabilities>,
    has_more: Signal<bool>,
    loading_older: Signal<bool>,
    truncated: Signal<bool>,
    pending: Signal<bool>,
    error: Signal<String>,
    draft: Signal<String>,
    drafts: Stored<HashMap<u64, String>>,
    agents: Signal<Vec<AgentOption>>,
    queued: Signal<Vec<String>>,
    controls: Signal<SessionControls>,
    query: Signal<String>,
    new_agent: Signal<Option<String>>,
    sheet_open: Signal<bool>,
    composer_height: Signal<Points>,
    follow_animated: Signal<bool>,
    saved: Stored<Option<Credentials>>,
    push_token: Signal<String>,
    push_tx: Stored<Option<mpsc::UnboundedSender<String>>>,
    wake: Stored<Arc<Notify>>,
    retry_wake: Stored<Arc<Notify>>,
    notice: Stored<Option<u64>>,
    pending_open: Stored<Option<u64>>,
    started: Stored<bool>,
}

impl Chat {
    pub(super) fn new(address: Signal<String>, routes: Signal<Vec<Route>>) -> Self {
        let saved = load_link();
        if let Some(credentials) = &saved {
            address.set(credentials.url.clone());
        }
        let phase = if saved.is_some() {
            Phase::Reconnecting
        } else {
            Phase::Offline
        };
        let reconnect = saved.as_ref().map(|_| ReconnectState::initial());
        let diag = if saved.is_some() {
            load_diag()
        } else {
            Vec::new()
        };
        Self {
            owner: Owner::current(),
            address,
            routes,
            invitation: signal(String::new()),
            phase: signal(phase),
            cancel: stored(None),
            approval: stored(None),
            commands: stored(None),
            workspace: signal(String::new()),
            agent: signal(None),
            sessions: signal(vec![]),
            current: signal(None),
            messages: signal(vec![]),
            expanded: signal(HashSet::new()),
            reconnect: signal(reconnect),
            diag: signal(diag),
            diag_open: signal(false),
            diag_copied: signal(false),
            interaction: signal(None),
            capabilities: signal(Capabilities::default()),
            has_more: signal(false),
            loading_older: signal(false),
            truncated: signal(false),
            pending: signal(false),
            error: signal(String::new()),
            draft: signal(String::new()),
            drafts: stored(load_drafts()),
            agents: signal(Vec::new()),
            queued: signal(Vec::new()),
            controls: signal(empty_controls()),
            query: signal(String::new()),
            new_agent: signal(None),
            sheet_open: signal(false),
            composer_height: signal(px(44.)),
            follow_animated: signal(false),
            saved: stored(saved),
            push_token: signal(load_push_token()),
            push_tx: stored(None),
            wake: stored(Arc::new(Notify::new())),
            retry_wake: stored(Arc::new(Notify::new())),
            notice: stored(None),
            pending_open: stored(None),
            started: stored(false),
        }
    }

    pub(super) fn start(self) {
        if !self.started.replace(true) {
            self.start_push();
            if self.saved.with(|saved| saved.is_some()) {
                self.ensure_notification_permission();
            }
        }
        if self.saved.with(|saved| saved.is_some())
            && self.cancel.with(|cancel| cancel.is_none())
        {
            self.resume();
        }
    }

    fn start_push(self) {
        let owner = self.owner;
        let mut signals = crate::push::subscribe();
        owner.run(|| {
            spawn(async move {
                while let Some(signal) = signals.recv().await {
                    self.handle_push(signal);
                }
            })
        });
        owner.run(|| {
            spawn(async move {
                if nsh_extra::push::available().await {
                    if let Ok(token) = nsh_extra::push::register().await {
                        crate::push::publish_token(token.as_str().to_owned());
                    }
                } else if let Some(token) = nsh_extra::push::token() {
                    crate::push::publish_token(token.as_str().to_owned());
                }
            })
        });
        owner.run(|| {
            spawn(async move {
                loop {
                    let id = next_notification_press().await;
                    if let Some(session) = id
                        .strip_prefix("approval:")
                        .and_then(|session| session.parse::<u64>().ok())
                    {
                        self.open_from_notice(session);
                    }
                }
            })
        });
    }

    fn handle_push(self, signal: crate::push::Signal) {
        match signal {
            crate::push::Signal::Token(token) => {
                save_push_token(&token);
                self.push_token.set(token.clone());
                self.push_tx.with(|sender| {
                    if let Some(sender) = sender {
                        let _ = sender.send(token);
                    }
                });
            }
            crate::push::Signal::Wake => {
                if self.saved.with(|saved| saved.is_some()) {
                    self.wake.with(|wake| wake.notify_waiters());
                    if self.phase.get_untracked() == Phase::Online {
                        crate::push::finish_wake(nsh_extra::push::BackgroundResult::NoData);
                    }
                } else {
                    crate::push::finish_wake(nsh_extra::push::BackgroundResult::NoData);
                }
            }
        }
    }

    fn open_from_notice(self, session: u64) {
        if self.phase.get_untracked() == Phase::Online {
            if self.pending.get_untracked() {
                self.pending_open.replace(Some(session));
                return;
            }
            if self.current.get_untracked().map(|current| current.id) != Some(session) {
                self.request(Command::Open { session });
            }
        } else if self.saved.with(|saved| saved.is_some()) {
            self.pending_open.replace(Some(session));
            self.wake.with(|wake| wake.notify_waiters());
        }
    }

    fn ensure_notification_permission(self) {
        self.owner.run(|| {
            spawn(async move {
                let permission = notification_permission().await;
                if permission == NotificationPermission::Default {
                    let _ = request_notification_permission().await;
                }
            })
        });
    }

    fn show_approval_notice(self, session: u64, title: &str, body: &str) {
        if self.notice.with(|notice| *notice == Some(session)) {
            return;
        }
        self.close_approval_notice();
        self.notice.replace(Some(session));
        let id = format!("approval:{session}");
        let title = title.to_owned();
        let body = body.to_owned();
        self.owner.run(|| {
            spawn(async move {
                let permission = notification_permission().await;
                let permission = if permission == NotificationPermission::Default {
                    request_notification_permission().await
                } else {
                    permission
                };
                if permission == NotificationPermission::Granted {
                    let _ = show_notification(Notification::new(id, title, body)).await;
                    set_badge(1);
                }
            })
        });
    }

    fn close_approval_notice(self) {
        if let Some(session) = self.notice.replace(None) {
            close_notification(format!("approval:{session}"));
            set_badge(0);
        }
    }

    fn log_event(self, event: DiagEvent) {
        let time = chrono::Local::now().format("%H:%M:%S").to_string();
        let entry = DiagEntry { time, event };
        self.diag.update(|entries| {
            entries.push(entry);
            if entries.len() > MAX_DIAG_ENTRIES {
                let excess = entries.len() - MAX_DIAG_ENTRIES;
                entries.drain(..excess);
            }
        });
        let entries = self.diag.with_untracked(|entries| entries.clone());
        save_diag(&entries);
        self.diag_copied.set(false);
    }

    fn clear_diag(self) {
        self.diag.set(Vec::new());
        self.diag_open.set(false);
        self.diag_copied.set(false);
        Storage::remove_item(DIAG_KEY);
    }

    fn copy_diag(self) {
        let relay = self.address.get_untracked();
        let lines = self.diag.with_untracked(|entries| {
            entries
                .iter()
                .map(|entry| format!("{}  {}", entry.time, entry.event.describe()))
                .collect::<Vec<_>>()
        });
        if lines.is_empty() {
            return;
        }
        let text = format!("Relay: {relay}\n{}", lines.join("\n"));
        let _ = set_clipboard_text(text);
        self.diag_copied.set(true);
    }

    fn retry_now(self) {
        let waiting = self
            .reconnect
            .with_untracked(|state| state.is_some_and(|state| state.retry_ms > 0));
        if !waiting {
            return;
        }
        self.reconnect.update(|state| {
            if let Some(state) = state {
                state.retry_ms = 0;
            }
        });
        self.log_event(DiagEvent::RetryNow);
        self.retry_wake.with(|wake| wake.notify_one());
    }

    async fn wait_retry(self, delay: Duration, stop: &mut oneshot::Receiver<()>) -> RetryWake {
        let wake = self.wake.with(|wake| wake.clone());
        let retry = self.retry_wake.with(|wake| wake.clone());
        let notified = wake.notified();
        let urgent = retry.notified();
        tokio::pin!(notified, urgent);
        tokio::select! {
            biased;
            _ = &mut *stop => RetryWake::Stop,
            _ = &mut urgent => RetryWake::Now,
            _ = &mut notified => RetryWake::Wake,
            _ = tokio::time::sleep(delay) => RetryWake::Wake,
        }
    }

    fn resume(self) {
        let Some(credentials) = self.saved.with(|saved| saved.as_ref().cloned()) else {
            self.phase.set(Phase::Offline);
            return;
        };
        let (cancel, rx) = oneshot::channel();
        self.cancel.replace(Some(cancel));
        self.retry_wake.replace(Arc::new(Notify::new()));
        self.reconnect.set(Some(ReconnectState::initial()));
        self.phase.set(Phase::Reconnecting);
        self.error.set(String::new());
        self.log_event(DiagEvent::ResumeStarted);
        self.ensure_notification_permission();
        self.owner.run(|| {
            spawn(async move {
                let mut stop = rx;
                self.drive(None, credentials, &mut stop).await;
            });
        });
    }

    pub(super) fn accept_link(self, link: probe::PairLink) {
        if self.phase.get_untracked() != Phase::Offline {
            return;
        }
        self.address.set(link.relay);
        self.invitation.set(link.ticket);
        self.connect();
    }

    fn connect(self) {
        if self.phase.get_untracked() != Phase::Offline {
            return;
        }
        dismiss_keyboard();
        let address = self.address.get_untracked();
        let ticket = self.invitation.get_untracked();
        if !sessions::is_session_invitation(&ticket) {
            self.error
                .set(crate::i18n::invitation_error(&ticket).into());
            return;
        }
        self.invitation.set(String::new());
        self.error.set(String::new());
        self.clear_diag();
        self.log_event(DiagEvent::ConnectStarted);
        self.phase.set(Phase::Connecting);
        let (cancel, rx) = oneshot::channel();
        self.cancel.replace(Some(cancel));
        self.owner.run(|| {
            spawn(async move {
                let mut stop = rx;
                let paired = tokio::select! {
                    biased;
                    _ = &mut stop => None,
                    result = sessions::phone_pair(&address, &ticket, |code, tx| {
                        self.approval.replace(Some(tx));
                        self.phase.set(Phase::Verify(code));
                    }) => Some(result),
                };
                let Some(result) = paired else {
                    self.finish_stopped(None).await;
                    return;
                };
                match result {
                    Ok((link, credentials)) => {
                        self.saved.replace(Some(credentials.clone()));
                        save_link(&credentials);
                        self.address.set(credentials.url.clone());
                        self.approval.replace(None);
                        self.phase.set(Phase::Online);
                        self.ensure_notification_permission();
                        self.drive(Some(link), credentials, &mut stop).await;
                    }
                    Err(err) => {
                        self.approval.replace(None);
                        self.cancel.replace(None);
                        self.phase.set(Phase::Offline);
                        self.error.set(link_error(err).to_owned());
                    }
                }
            });
        });
    }

    fn disconnect(self) {
        if let Some(tx) = self.cancel.replace(None) {
            let _ = tx.send(());
        }
    }

    fn reset_view(self) {
        self.close_approval_notice();
        crate::push::finish_wake(nsh_extra::push::BackgroundResult::NoData);
        self.pending_open.replace(None);
        self.set_conversation_route(None);
        self.current.set(None);
        self.sessions.set(Vec::new());
        self.messages.set(Vec::new());
        self.expanded.update(HashSet::clear);
        self.interaction.set(None);
        self.capabilities.set(Capabilities::default());
        self.has_more.set(false);
        self.loading_older.set(false);
        self.truncated.set(false);
        self.agents.set(Vec::new());
        self.queued.set(Vec::new());
        self.controls.set(empty_controls());
        self.sheet_open.set(false);
        self.composer_height.set(px(44.));
        self.follow_animated.set(false);
        self.agent.set(None);
        self.draft.set(String::new());
        self.drafts.with(|drafts| {
            drafts.clear();
            save_drafts(drafts);
        });
    }

    fn set_draft(self, text: String) {
        self.draft.set(text.clone());
        if let Some(session) = self.current.get_untracked() {
            self.drafts.with(|drafts| {
                if text.is_empty() {
                    drafts.remove(&session.id);
                } else {
                    drafts.insert(session.id, text);
                }
                save_drafts(drafts);
            });
        }
    }

    fn clear_draft(self) {
        self.draft.set(String::new());
        self.composer_height.set(px(44.));
        if let Some(session) = self.current.get_untracked() {
            self.drafts.with(|drafts| {
                drafts.remove(&session.id);
                save_drafts(drafts);
            });
        }
    }

    async fn finish_stopped(self, credentials: Option<&Credentials>) {
        self.approval.replace(None);
        self.cancel.replace(None);
        self.commands.replace(None);
        self.saved.replace(None);
        forget_link();
        self.reconnect.set(None);
        self.clear_diag();
        self.reset_view();
        self.workspace.set(String::new());
        self.pending.set(false);
        self.error.set(String::new());
        self.phase.set(Phase::Offline);
        if let Some(credentials) = credentials {
            let _ = tokio::time::timeout(
                Duration::from_secs(2),
                sessions::revoke_phone_credentials(credentials),
            )
            .await;
        }
    }

    fn expire(self, err: Failure) {
        self.approval.replace(None);
        self.cancel.replace(None);
        self.commands.replace(None);
        self.saved.replace(None);
        forget_link();
        self.reconnect.set(None);
        self.clear_diag();
        self.reset_view();
        self.workspace.set(String::new());
        self.pending.set(false);
        self.phase.set(Phase::Offline);
        self.error.set(resume_error(err).to_owned());
    }

    async fn drive(
        self,
        initial: Option<sessions::Phone>,
        credentials: Credentials,
        stop: &mut oneshot::Receiver<()>,
    ) {
        let mut pending = initial;
        let mut retry = Duration::from_millis(500);
        let mut attempt = 0u32;
        loop {
            let mut link = match pending.take() {
                Some(link) => link,
                None => {
                    let result = tokio::select! {
                        biased;
                        _ = &mut *stop => {
                            self.finish_stopped(Some(&credentials)).await;
                            return;
                        }
                        result = sessions::phone_resume(&credentials) => result,
                    };
                    match result {
                        Ok(link) => link,
                        Err(err) if is_permanent(err) => {
                            self.expire(err);
                            return;
                        }
                        Err(err) => {
                            attempt += 1;
                            let retry_ms = retry.as_millis() as u64;
                            self.phase.set(Phase::Reconnecting);
                            self.reconnect.set(Some(ReconnectState {
                                attempt,
                                last_error: Some(err),
                                dropped: false,
                                retry_ms,
                            }));
                            self.log_event(DiagEvent::AttemptFailed(err));
                            match self.wait_retry(retry, stop).await {
                                RetryWake::Stop => {
                                    self.finish_stopped(Some(&credentials)).await;
                                    return;
                                }
                                RetryWake::Now => retry = Duration::from_millis(500),
                                RetryWake::Wake => retry = next_retry(retry),
                            }
                            self.reconnect.update(|state| {
                                if let Some(state) = state {
                                    state.retry_ms = 0;
                                }
                            });
                            continue;
                        }
                    }
                }
            };
            self.phase.set(Phase::Online);
            retry = Duration::from_millis(500);
            attempt = 0;
            self.reconnect.set(None);
            self.log_event(DiagEvent::Connected);
            let end = self.serve_link(&mut link, stop).await;
            self.push_tx.replace(None);
            match end {
                ServeEnd::Stopped => {
                    let _ = tokio::time::timeout(Duration::from_secs(1), link.revoke()).await;
                    self.finish_stopped(None).await;
                    return;
                }
                ServeEnd::Failed(err) if is_permanent(err) => {
                    let _ = tokio::time::timeout(Duration::from_secs(1), link.revoke()).await;
                    self.expire(err);
                    return;
                }
                ServeEnd::Failed(err) => {
                    attempt += 1;
                    let retry_ms = retry.as_millis() as u64;
                    self.phase.set(Phase::Reconnecting);
                    self.commands.replace(None);
                    self.pending.set(false);
                    self.reconnect.set(Some(ReconnectState {
                        attempt,
                        last_error: Some(err),
                        dropped: true,
                        retry_ms,
                    }));
                    self.log_event(DiagEvent::ConnectionLost(err));
                    drop(link);
                    match self.wait_retry(retry, stop).await {
                        RetryWake::Stop => {
                            self.finish_stopped(Some(&credentials)).await;
                            return;
                        }
                        RetryWake::Now => retry = Duration::from_millis(500),
                        RetryWake::Wake => retry = next_retry(retry),
                    }
                    self.reconnect.update(|state| {
                        if let Some(state) = state {
                            state.retry_ms = 0;
                        }
                    });
                }
            }
        }
    }

    async fn serve_link(
        self,
        link: &mut sessions::Phone,
        stop: &mut oneshot::Receiver<()>,
    ) -> ServeEnd {
        let (tx, mut rx) = mpsc::channel(1);
        self.commands.replace(Some(tx));
        self.pending.set(false);
        if let Some(session) = self.pending_open.replace(None)
            && self
                .commands
                .with(|commands| commands.as_ref().is_some_and(|commands| commands.try_send(Command::Open { session }).is_ok()))
        {
            self.pending.set(true);
        }
        let (push_tx, mut push_rx) = mpsc::unbounded_channel::<String>();
        self.push_tx.replace(Some(push_tx));
        let mut registered_token = String::new();
        let initial_token = self.push_token.get_untracked();
        if !initial_token.is_empty() {
            match link.register_push(&initial_token).await {
                Ok(()) => registered_token = initial_token,
                Err(Failure::Rejected | Failure::RateLimited) => {}
                Err(err) => return ServeEnd::Failed(err),
            }
        }
        let mut id = 0;
        let mut pending = None;
        let mut deadline = tokio::time::Instant::now() + Duration::from_secs(15);
        loop {
            tokio::select! {
                biased;
                _ = &mut *stop => {
                    self.commands.replace(None);
                    self.pending.set(false);
                    return ServeEnd::Stopped;
                }
                Some(token) = push_rx.recv() => {
                    if !token.is_empty() && token != registered_token {
                        match link.register_push(&token).await {
                            Ok(()) => registered_token = token,
                            Err(Failure::Rejected | Failure::RateLimited) => {}
                            Err(err) => return ServeEnd::Failed(err),
                        }
                    }
                }
                Some(command) = rx.recv(), if pending.is_none() => {
                    id += 1;
                    let sent = matches!(command, Command::Send { .. });
                    if let Err(err) = link.send(&Query { id, command }).await {
                        self.commands.replace(None);
                        self.pending.set(false);
                        return ServeEnd::Failed(err);
                    }
                    pending = Some(sent);
                    deadline = tokio::time::Instant::now() + Duration::from_secs(20);
                }
                result = link.recv() => {
                    let update = match result {
                        Ok(update) => update,
                        Err(err) => {
                            self.commands.replace(None);
                            self.pending.set(false);
                            return ServeEnd::Failed(err);
                        }
                    };
                    let Update { reply, view } = update;
                    if reply != 0 {
                        if reply != id || pending.is_none() {
                            self.commands.replace(None);
                            self.pending.set(false);
                            return ServeEnd::Failed(Failure::Protocol);
                        }
                        if pending.take() == Some(true) && !matches!(view, View::Error { .. }) {
                            self.clear_draft();
                        }
                        self.pending.set(false);
                    }
                    self.apply(view);
                }
                _ = tokio::time::sleep_until(deadline), if pending.is_some() || self.phase.get_untracked() != Phase::Online => {
                    self.commands.replace(None);
                    self.pending.set(false);
                    return ServeEnd::Failed(Failure::Timeout);
                }
            }
        }
    }

    fn apply(self, view: View) {
        crate::push::finish_wake(nsh_extra::push::BackgroundResult::NewData);
        self.loading_older.set(false);
        match view {
            View::Sessions {
                workspace,
                agent,
                agents,
                sessions,
                truncated,
                capabilities,
            } => {
                if capabilities.approvals
                    && let Some((id, title)) = sessions
                        .iter()
                        .find(|session| session.status == Status::Approval)
                        .map(|session| (session.id, session.title.clone()))
                {
                    let heading = tr("Approval required", "需要审批");
                    self.show_approval_notice(id, heading, &title);
                } else {
                    self.close_approval_notice();
                }
                self.workspace.set(workspace);
                self.agent.set(agent);
                self.agents.set(agents);
                self.sessions.set(sessions);
                self.capabilities.set(capabilities);
                self.interaction.set(None);
                self.queued.set(Vec::new());
                self.controls.set(empty_controls());
                self.sheet_open.set(false);
                if let Some(session) = self.current.get_untracked() {
                    let text = self.draft.get_untracked();
                    if !text.is_empty() {
                        self.drafts.with(|drafts| {
                            drafts.insert(session.id, text);
                            save_drafts(drafts);
                        });
                    }
                    self.draft.set(String::new());
                }
                self.current.set(None);
                self.messages.set(Vec::new());
                self.expanded.update(HashSet::clear);
                self.has_more.set(false);
                self.truncated.set(truncated);
                self.phase.set(Phase::Online);
                self.set_conversation_route(None);
            }
            View::Conversation {
                session,
                messages,
                interaction,
                queued,
                controls,
                has_more,
                truncated,
                capabilities,
            } => {
                if capabilities.approvals
                    && let Some(Interaction::Approval { tool, summary, .. }) = &interaction
                {
                    let heading = tr("Approval required", "需要审批");
                    let body = format!("{tool} · {summary}");
                    self.show_approval_notice(session.id, heading, &body);
                } else {
                    self.close_approval_notice();
                }
                self.capabilities.set(capabilities);
                self.interaction.set(interaction);
                self.queued.set(queued);
                self.controls.set(controls);
                let previous = self.current.with_untracked(|v| v.as_ref().map(|s| s.id));
                if previous != Some(session.id) {
                    self.draft.set(self.drafts.with(|drafts| {
                        let text = drafts.remove(&session.id).unwrap_or_default();
                        save_drafts(drafts);
                        text
                    }));
                    self.messages.set(messages);
                    self.expanded.update(HashSet::clear);
                    self.has_more.set(has_more);
                    self.truncated.set(truncated);
                    self.sheet_open.set(false);
                    self.composer_height.set(px(44.));
                    self.follow_animated.set(false);
                    self.set_conversation_route(Some(session.id));
                } else {
                    let old_first = self.messages.with_untracked(|rows| rows.first().map(message_id));
                    let new_first = messages.first().map(message_id);
                    let replace = old_first.is_none()
                        || messages.is_empty()
                        || new_first.is_some_and(|first| first <= old_first.unwrap());
                    if replace {
                        self.messages.set(messages);
                        self.has_more.set(has_more);
                        self.truncated.set(truncated);
                    } else {
                        let merged = merge_messages(
                            self.messages.with_untracked(|rows| rows.clone()),
                            messages,
                        );
                        self.messages.set(merged);
                        self.truncated.set(self.truncated.get() || truncated);
                    }
                }
                self.current.set(Some(session));
            }
            View::History {
                session,
                messages,
                has_more,
                truncated,
            } => {
                if self.current.get_untracked().map(|s| s.id) == Some(session) {
                    let merged = merge_messages(
                        messages,
                        self.messages.with_untracked(|rows| rows.clone()),
                    );
                    self.messages.set(merged);
                    self.has_more.set(has_more);
                    self.truncated.set(self.truncated.get() || truncated);
                }
            }
            View::Error { reason } => {
                self.error.set(request_error(reason).to_owned());
                if reason == Problem::Missing {
                    self.current.set(None);
                    self.messages.set(vec![]);
                    self.expanded.update(HashSet::clear);
                    self.has_more.set(false);
                    self.interaction.set(None);
                    self.draft.set(String::new());
                    self.sessions.set(Vec::new());
                    self.set_conversation_route(None);
                    self.request(Command::List {});
                }
            }
        }
    }

    fn request(self, command: Command) {
        if self.pending.get_untracked() {
            return;
        }
        self.error.set(String::new());
        if self
            .commands
            .with(|tx| tx.as_ref().is_some_and(|tx| tx.try_send(command).is_ok()))
        {
            self.pending.set(true);
        } else {
            self.error.set(link_error(Failure::Transport).to_owned());
        }
    }

    fn send(self) {
        let Some(s) = self.current.get_untracked() else {
            return;
        };
        let can_queue = self.capabilities.with(|c| c.queue);
        let sendable = s.status == Status::Idle
            || (can_queue && matches!(s.status, Status::Running | Status::Approval));
        if !s.writable || !sendable {
            return;
        }
        let text = self.draft.get_untracked().trim().to_owned();
        if text.is_empty() || text.len() > MAX_PROMPT_BYTES {
            self.error
                .set(request_error(Problem::InvalidPrompt).to_owned());
            return;
        }
        self.request(Command::Send {
            session: s.id,
            text,
        });
    }

    fn create_session(self) {
        let agent = self.new_agent.get_untracked();
        self.request(Command::New { agent });
    }

    fn set_model(self, model: ModelOption) {
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        self.request(Command::SetModel {
            session: session.id,
            id: model.id,
            provider: model.provider,
        });
    }

    fn set_effort(self, effort: Option<String>) {
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        self.request(Command::SetEffort {
            session: session.id,
            effort,
        });
    }

    fn set_permission_mode(self, mode: String) {
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        self.request(Command::SetPermissionMode {
            session: session.id,
            mode,
        });
    }

    fn rename(self) {
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        self.sheet_open.set(false);
        let previous = session.title.clone();
        self.owner.run(|| {
            spawn(async move {
                let answer = alert_dialog()
                    .title(tr("Rename session", "重命名会话"))
                    .input(
                        AlertDialogInput::new()
                            .default_value(previous.clone())
                            .placeholder(tr("Session title", "会话标题"))
                            .select_text_on_focus(true)
                            .required(true),
                    )
                    .cancel("cancel", tr("Cancel", "取消"))
                    .action("rename", tr("Rename", "重命名"))
                    .show();
                let Ok(result) = answer.await else {
                    return;
                };
                if result.action.as_deref() != Some("rename") {
                    return;
                }
                let Some(title) = result.value else {
                    return;
                };
                let title = title.trim().to_owned();
                if title.is_empty() || title == previous {
                    return;
                }
                self.request(Command::Rename {
                    session: session.id,
                    title,
                });
            });
        });
    }

    fn delete_session(self) {
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        self.sheet_open.set(false);
        let message = delete_session_message(&session.title);
        self.owner.run(|| {
            spawn(async move {
                let answer = alert_dialog()
                    .title(tr("Delete session?", "删除会话？"))
                    .description(message)
                    .cancel("cancel", tr("Cancel", "取消"))
                    .destructive("delete", tr("Delete", "删除"))
                    .show();
                if answer.await.is_ok_and(|result| result.action.as_deref() == Some("delete")) {
                    self.request(Command::Delete {
                        session: session.id,
                    });
                }
            });
        });
    }

    fn pin_session(self) {
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        self.sheet_open.set(false);
        self.request(Command::Pin {
            session: session.id,
            pinned: !session.pinned,
        });
    }

    fn archive_session(self) {
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        self.sheet_open.set(false);
        self.request(Command::Archive {
            session: session.id,
            archived: true,
        });
    }

    fn load_older(self) {
        if !self.has_more.get_untracked() || self.pending.get_untracked() {
            return;
        }
        let Some(session) = self.current.get_untracked() else {
            return;
        };
        let Some(before) = self.messages.with_untracked(|rows| rows.first().map(message_id)) else {
            return;
        };
        self.request(Command::History {
            session: session.id,
            before,
        });
        if self.pending.get_untracked() {
            self.loading_older.set(true);
        }
    }

    fn stop(self) {
        let Some(s) = self.current.get_untracked() else {
            return;
        };
        self.request(Command::Stop { session: s.id });
    }

    fn respond(self, decision: Decision) {
        let Some(s) = self.current.get_untracked() else {
            return;
        };
        let Some(Interaction::Approval { request_id, .. }) = self.interaction.get_untracked()
        else {
            return;
        };
        self.request(Command::Respond {
            session: s.id,
            request_id,
            decision,
        });
    }

    fn set_conversation_route(self, id: Option<u64>) {
        self.routes.update(|routes| {
            routes.retain(|route| !matches!(route, Route::Conversation(_)));
            if let Some(id) = id {
                routes.push(Route::Conversation(id));
            }
        });
    }

    fn leave_conversation(self) {
        self.set_conversation_route(None);
        dismiss_keyboard();
        self.request(Command::List {});
    }

    fn decision_button(
        self,
        id: &'static str,
        label: impl Fn() -> &'static str + 'static,
        decision: Decision,
        primary: bool,
    ) -> impl IntoElement {
        button()
            .test_id(id)
            .flex_1()
            .min_w(px(0.))
            .h(px(44.))
            .rounded(px(14.))
            .items_center()
            .justify_center()
            .disabled(move || self.pending.get())
            .bg(if primary {
                BLUE_BUTTON
            } else {
                MUTED.opacity(0.14)
            })
            .active(|s| s.opacity(0.78))
            .on_press(move || self.respond(decision))
            .child(
                text(label)
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if primary { WHITE } else { INK }),
            )
    }

    fn approval_panel(self) -> impl IntoElement {
        view()
            .w_full()
            .px(px(12.))
            .pt(px(6.))
            .child(when(
                move || self.interaction.with(Option::is_some),
                move || {
                    view()
                        .w_full()
                        .rounded(px(20.))
                        .bg(PANEL)
                        .border_1()
                        .border_color(RED.opacity(0.22))
                        .p(px(14.))
                        .gap(px(10.))
                        .child(
                            text(move || tr("Approval required", "需要审批"))
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(RED),
                        )
                        .child(
                            view()
                                .gap(px(2.))
                                .child(
                                    text(move || match self.interaction.get() {
                                        Some(Interaction::Approval { tool, .. }) => tool,
                                        None => String::new(),
                                    })
                                    .font_family("monospace")
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(15.))
                                    .text_color(INK),
                                )
                                .child(
                                    text(move || match self.interaction.get() {
                                        Some(Interaction::Approval { summary, .. }) => summary,
                                        None => String::new(),
                                    })
                                    .text_size(px(14.))
                                    .line_height(px(20.))
                                    .text_color(MUTED),
                                ),
                        )
                        .child(
                            view()
                                .flex_row()
                                .gap(px(8.))
                                .child(self.decision_button(
                                    "chat-deny",
                                    || tr("Deny", "拒绝"),
                                    Decision::Deny,
                                    false,
                                ))
                                .child(self.decision_button(
                                    "chat-allow-once",
                                    || tr("Allow once", "允许一次"),
                                    Decision::AllowOnce,
                                    true,
                                ))
                                .child(when(
                                    move || self.capabilities.with(|c| c.allow_always),
                                    move || {
                                        self.decision_button(
                                            "chat-allow-always",
                                            || tr("Always", "始终允许"),
                                            Decision::AllowAlways,
                                            false,
                                        )
                                    },
                                )),
                        )
                },
            ))
    }

    fn error_view(self) -> impl IntoElement {
        when(
            move || !self.error.get().is_empty(),
            move || {
                text(move || self.error.get())
                    .test_id("chat-error")
                    .text_size(px(14.))
                    .text_color(RED)
                    .py(px(8.))
            },
        )
    }

    pub(super) fn home_page(self, routes: Signal<Vec<Route>>) -> NavPage {
        let title = move || {
            if self.phase.get() == Phase::Online {
                tr("Sessions", "会话")
            } else {
                tr("Connect desktop", "连接桌面")
            }
        };
        header_style(nav_page().title(title).header_back_title(title)).child(
            view()
                .flex_1()
                .w_full()
                .items_center()
                .pb_keyboard()
                .child(
                    view()
                        .w_full()
                        .flex_1()
                        .max_w(px(620.))
                        .pl_safe_area()
                        .pr_safe_area()
                        .pb_safe_area_plus(px(10.))
                        .child(when(
                            move || self.phase.get() != Phase::Online,
                            move || self.pairing(routes),
                        ))
                        .child(when(
                            move || self.phase.get() == Phase::Online,
                            move || self.index(),
                        )),
                ),
        )
    }

    pub(super) fn conversation_page(self) -> NavPage {
        let title = move || {
            self.current
                .get()
                .map(|s| s.title)
                .unwrap_or_default()
        };
        let status = move || {
            self.current
                .get()
                .map(|s| format!("{} · {}", s.agent, status_label(s.status)))
                .unwrap_or_default()
        };
        header_style(
            nav_page()
                .title(title)
                .header_title(
                    view()
                        .items_center()
                        .min_w(px(0.))
                        .gap(px(1.))
                        .child(
                            text(title)
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(16.))
                                .text_color(INK),
                        )
                        .child(
                            text(status)
                                .test_id("chat-status")
                                .truncate()
                                .text_size(px(12.))
                                .text_color(move || {
                                    self.current.get().map(|s| tint(s.status)).unwrap_or(MUTED)
                                }),
                        ),
                )
                .header_right_items(move || {
                    if !self.capabilities.with(|c| c.manage) {
                        return Vec::new();
                    }
                    let pinned = self.current.get().is_some_and(|s| s.pinned);
                    let busy = self.pending.get();
                    vec![
                        HeaderItem::symbol("ellipsis")
                            .key("chat-more")
                            .label(tr("More", "更多"))
                            .menu([
                                MenuItem::new(tr("Rename", "重命名"))
                                    .symbol("pencil")
                                    .disabled(busy)
                                    .on_select(move || self.rename()),
                                MenuItem::new(if pinned {
                                    tr("Unpin", "取消置顶")
                                } else {
                                    tr("Pin", "置顶")
                                })
                                .symbol(if pinned { "pin.slash" } else { "pin" })
                                .disabled(busy)
                                .on_select(move || self.pin_session()),
                                MenuItem::new(tr("Archive", "归档"))
                                    .symbol("archivebox")
                                    .disabled(busy)
                                    .on_select(move || self.archive_session()),
                                MenuItem::new(tr("Delete", "删除"))
                                    .symbol("trash")
                                    .destructive(true)
                                    .disabled(busy)
                                    .on_select(move || self.delete_session()),
                            ]),
                    ]
                })
                .header_right(when(
                    move || self.capabilities.with(|c| c.manage),
                    move || self.more_menu(),
                ))
                .on_dismiss(move || self.leave_conversation()),
        )
        .child(
            view()
                .flex_1()
                .w_full()
                .items_center()
                .pb_keyboard()
                .child(
                    view()
                        .w_full()
                        .flex_1()
                        .max_w(px(620.))
                        .pl_safe_area()
                        .pr_safe_area()
                        .pb_safe_area_plus(px(10.))
                        .child(self.conversation()),
                ),
        )
    }

    fn pairing(self, routes: Signal<Vec<Route>>) -> impl IntoElement {
        let idle = move || self.phase.get() == Phase::Offline;
        let resuming = move || self.saved.with(|saved| saved.is_some());
        scroll()
            .flex_1()
            .w_full()
            .keyboard_taps(KeyboardTaps::Handled)
            .keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
            .child(
                view()
                    .w_full()
                    .px(px(20.))
                    .pt(px(14.))
                    .pb(px(20.))
                    .gap(px(16.))
                    .child(
                        text("NATIVE AGENT  /  NSH")
                            .font_family("monospace")
                            .font_weight(FontWeight::SEMIBOLD)
                            .letter_spacing(px(1.1))
                            .text_size(px(11.))
                            .text_color(BLUE),
                    )
                    .child(when(move || idle() && !resuming(), move || {
                        view().gap(px(14.))
                            .child(
                                text(move || tr(
                                    "Open a project on your computer. In Settings → Mobile test, create a session invitation, then scan its QR code with your camera (or copy the invitation).",
                                    "在电脑上打开项目，前往「设置 → 手机联测」，生成会话邀请后用相机扫描二维码（或复制邀请）。",
                                ))
                                .text_size(px(15.))
                                .line_height(px(22.))
                                .text_color(MUTED),
                            )
                            .child(
                                view()
                                    .w_full()
                                    .rounded(px(22.))
                                    .bg(PANEL)
                                    .border_1()
                                    .border_color(MUTED.opacity(0.14))
                                    .p(px(16.))
                                    .gap(px(12.))
                                    .child(
                                        view()
                                            .gap(px(6.))
                                            .child(label(|| tr("Relay address", "中继地址")))
                                            .child(
                                                input()
                                                    .test_id("chat-relay")
                                                    .label(move || tr("Relay address", "中继地址"))
                                                    .value(move || self.address.get())
                                                    .on_change(move |s: &str| self.address.set(s.into()))
                                                    .keyboard_type(KeyboardType::Url)
                                                    .auto_capitalize(AutoCapitalize::None)
                                                    .auto_correct(false)
                                                    .h(px(48.))
                                                    .px(px(12.))
                                                    .rounded(px(14.))
                                                    .bg(PAPER)
                                                    .border_1()
                                                    .border_color(MUTED.opacity(0.16))
                                                    .focus(|s| s.border_color(BLUE))
                                                    .text_size(px(14.))
                                                    .font_family("monospace")
                                                    .text_color(INK),
                                            ),
                                    )
                                    .child(
                                        view()
                                            .gap(px(6.))
                                            .child(label(|| tr("Session invitation", "会话邀请")))
                                            .child(
                                                view()
                                                    .w_full()
                                                    .h(px(48.))
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(4.))
                                                    .pl(px(12.))
                                                    .pr(px(2.))
                                                    .rounded(px(14.))
                                                    .bg(PAPER)
                                                    .border_1()
                                                    .border_color(MUTED.opacity(0.16))
                                                    .child(
                                                        input()
                                                            .test_id("chat-invite")
                                                            .label(move || tr("Session invitation", "会话邀请"))
                                                            .placeholder(move || tr("Paste chat1:… from your desktop", "粘贴以 chat1: 开头的邀请"))
                                                            .masked(true)
                                                            .auto_correct(false)
                                                            .auto_capitalize(AutoCapitalize::None)
                                                            .max_length(256)
                                                            .value(move || self.invitation.get())
                                                            .on_change(move |s: &str| {
                                                                self.invitation.set(s.into());
                                                                self.error.set(String::new());
                                                            })
                                                            .on_submit(move |_: &str| self.connect())
                                                            .flex_1()
                                                            .min_w(px(0.))
                                                            .h(px(44.))
                                                            .text_color(INK)
                                                            .text_size(px(15.)),
                                                    )
                                                    .child(
                                                        button()
                                                            .test_id("chat-paste")
                                                            .h(px(44.))
                                                            .px(px(10.))
                                                            .rounded(px(11.))
                                                            .items_center()
                                                            .justify_center()
                                                            .bg(BLUE.opacity(0.10))
                                                            .active(|s| s.opacity(0.65))
                                                            .on_press(move || {
                                                                let answer = clipboard_text();
                                                                self.owner.run(|| { spawn(async move {
                                                                    let pasted = answer.await;
                                                                    if !idle() { return; }
                                                                    if sessions::is_session_invitation(&pasted) {
                                                                        self.invitation.set(pasted.trim().to_owned());
                                                                        self.error.set(String::new());
                                                                    } else {
                                                                        self.invitation.set(String::new());
                                                                        self.error.set(crate::i18n::invitation_error(&pasted).into());
                                                                    }
                                                                }); });
                                                            })
                                                            .child(
                                                                text(|| tr("Paste", "粘贴"))
                                                                    .text_size(px(13.))
                                                                    .font_weight(FontWeight::SEMIBOLD)
                                                                    .text_color(BLUE),
                                                            ),
                                                    ),
                                            ),
                                    ),
                            )
                            .child(action("chat-connect", || tr("Connect", "连接"), move || self.connect()))
                            .child(self.error_view())
                            .child(
                                view().w_full().items_center().child(link(
                                    "show-diagnostics",
                                    || tr("Test connection only", "仅测试连接"),
                                    move || {
                                        self.invitation.set(String::new());
                                        open_diagnostics(routes);
                                    },
                                )),
                            )
                    }))
                    .child(when(move || !idle() && resuming(), move || {
                        let state = computed(move || {
                            self.reconnect
                                .get()
                                .unwrap_or_else(ReconnectState::initial)
                        });
                        view()
                            .w_full()
                            .rounded(px(22.))
                            .bg(PANEL)
                            .border_1()
                            .border_color(MUTED.opacity(0.14))
                            .p(px(20.))
                            .gap(px(10.))
                            .child(
                                text(move || match self.phase.get() {
                                    Phase::Reconnecting => tr("Reconnecting to your desktop…", "正在重新连接桌面端…"),
                                    _ => tr("Connecting…", "正在连接…"),
                                })
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(17.))
                                .text_color(INK),
                            )
                            .child(
                                text(move || {
                                    let state = state.get();
                                    match state.last_error {
                                        Some(error) => reconnect_reason(error, state.dropped),
                                        None => tr("Connecting to relay…", "正在连接中继…"),
                                    }
                                })
                                .test_id("chat-reconnect-reason")
                                .text_size(px(14.))
                                .line_height(px(20.))
                                .text_color(INK),
                            )
                            .child(
                                text(move || {
                                    let state = state.get();
                                    reconnect_progress(state.attempt, state.retry_ms)
                                })
                                .test_id("chat-reconnect-detail")
                                .text_size(px(12.))
                                .text_color(MUTED),
                            )
                            .child(
                                text(move || self.address.get())
                                    .font_family("monospace")
                                    .selectable(true)
                                    .text_size(px(11.5))
                                    .text_color(MUTED),
                            )
                            .child(
                                view()
                                    .w_full()
                                    .flex_row()
                                    .gap(px(8.))
                                    .child(
                                        button()
                                            .test_id("chat-retry-now")
                                            .flex_1()
                                            .h(px(44.))
                                            .rounded(px(12.))
                                            .items_center()
                                            .justify_center()
                                            .bg(BLUE.opacity(0.10))
                                            .disabled(move || state.get().retry_ms == 0)
                                            .active(|s| s.opacity(0.65))
                                            .on_press(move || self.retry_now())
                                            .child(
                                                text(|| tr("Retry now", "立即重试"))
                                                    .text_size(px(14.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(move || {
                                                        if state.get().retry_ms == 0 {
                                                            MUTED
                                                        } else {
                                                            BLUE
                                                        }
                                                    }),
                                            ),
                                    )
                                    .child(
                                        button()
                                            .test_id("chat-reconnect-diagnostics")
                                            .flex_1()
                                            .h(px(44.))
                                            .rounded(px(12.))
                                            .items_center()
                                            .justify_center()
                                            .bg(MUTED.opacity(0.10))
                                            .active(|s| s.opacity(0.65))
                                            .on_press(move || open_diagnostics(routes))
                                            .child(
                                                text(|| tr("Connection diagnostics", "连接诊断"))
                                                    .text_size(px(14.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(INK),
                                            ),
                                    ),
                            )
                            .child(label(|| tr(
                                "This pairing stays on this phone and reconnects automatically.",
                                "此配对保存在手机上，网络恢复后会自动重连。",
                            )))
                            .child(
                                collapsible()
                                    .open(self.diag_open)
                                    .reveal(true)
                                    .content(
                                        view()
                                            .w_full()
                                            .rounded(px(14.))
                                            .bg(PAPER)
                                            .p(px(12.))
                                            .gap(px(8.))
                                            .child(
                                                view()
                                                    .w_full()
                                                    .flex_row()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(
                                                        text(|| tr("Recent activity", "最近日志"))
                                                            .text_size(px(12.))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(INK),
                                                    )
                                                    .child(
                                                        button()
                                                            .test_id("chat-reconnect-copy-log")
                                                            .h(px(32.))
                                                            .px(px(8.))
                                                            .rounded(px(8.))
                                                            .items_center()
                                                            .justify_center()
                                                            .active(|s| s.opacity(0.6))
                                                            .on_press(move || self.copy_diag())
                                                            .child(
                                                                text(move || {
                                                                    if self.diag_copied.get() {
                                                                        tr("Copied", "已复制")
                                                                    } else {
                                                                        tr("Copy", "复制")
                                                                    }
                                                                })
                                                                .text_size(px(12.))
                                                                .font_weight(FontWeight::SEMIBOLD)
                                                                .text_color(BLUE),
                                                            ),
                                                    ),
                                            )
                                            .child(dynamic(move || {
                                                let entries = self.diag.get();
                                                if entries.is_empty() {
                                                    return view()
                                                        .child(
                                                            text(|| tr("No activity yet.", "暂无记录。"))
                                                                .text_size(px(11.5))
                                                                .text_color(MUTED),
                                                        )
                                                        .into_element();
                                                }
                                                view()
                                                    .w_full()
                                                    .gap(px(4.))
                                                    .children(entries.into_iter().map(|entry| {
                                                        text(format!(
                                                            "{}  {}",
                                                            entry.time,
                                                            entry.event.describe()
                                                        ))
                                                        .selectable(true)
                                                        .font_family("monospace")
                                                        .text_size(px(11.))
                                                        .line_height(px(16.))
                                                        .text_color(MUTED)
                                                    }))
                                                    .into_element()
                                            })),
                                    )
                                    .child(
                                        button()
                                            .test_id("chat-reconnect-log-toggle")
                                            .w_full()
                                            .h(px(40.))
                                            .rounded(px(10.))
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .expanded(move || Some(self.diag_open.get()))
                                            .active(|s| s.opacity(0.6))
                                            .on_press(move || {
                                                self.diag_open.update(|open| *open = !*open)
                                            })
                                            .child(
                                                text(move || {
                                                    if self.diag_open.get() {
                                                        tr("Hide recent activity", "收起最近日志")
                                                    } else {
                                                        tr("Show recent activity", "查看最近日志")
                                                    }
                                                })
                                                .text_size(px(13.))
                                                .text_color(BLUE),
                                            )
                                            .child(dynamic(move || {
                                                icon(
                                                    if self.diag_open.get() {
                                                        ICON_CHEVRON_DOWN
                                                    } else {
                                                        ICON_CHEVRON_RIGHT
                                                    },
                                                    14.0,
                                                    BLUE,
                                                )
                                                .into_element()
                                            })),
                                    ),
                            )
                            .child(
                                view().w_full().items_center().child(link(
                                    "chat-forget",
                                    || tr("Forget this desktop", "忘记此桌面端"),
                                    move || self.disconnect(),
                                )),
                            )
                    }))
                    .child(when(move || !idle() && !resuming(), move || {
                        view().gap(px(14.))
                            .child(
                                view()
                                    .w_full()
                                    .rounded(px(22.))
                                    .bg(PANEL)
                                    .border_1()
                                    .border_color(MUTED.opacity(0.14))
                                    .p(px(20.))
                                    .gap(px(16.))
                                    .child(
                                        text(move || match self.phase.get() {
                                            Phase::Verify(_) => tr("Compare this code with your desktop. Confirm on both devices only if they match.", "请与桌面核对验证码，仅在一致时于两端确认。"),
                                            Phase::Waiting => tr("Waiting for desktop confirmation…", "等待桌面端确认…"),
                                            _ => tr("Connecting…", "正在连接…"),
                                        })
                                        .text_size(px(15.))
                                        .line_height(px(22.))
                                        .text_color(MUTED),
                                    )
                                    .child(when(move || matches!(self.phase.get(), Phase::Verify(_)), move || {
                                        view().gap(px(4.))
                                            .child(
                                                view()
                                                    .w_full()
                                                    .rounded(px(16.))
                                                    .bg(PAPER)
                                                    .py(px(22.))
                                                    .items_center()
                                                    .justify_center()
                                                    .child(
                                                        text(move || match self.phase.get() {
                                                            Phase::Verify(code) => code,
                                                            _ => String::new(),
                                                        })
                                                        .test_id("chat-code")
                                                        .font_family("monospace")
                                                        .font_weight(FontWeight::BOLD)
                                                        .letter_spacing(px(2.))
                                                        .text_size(px(30.))
                                                        .text_color(INK),
                                                    ),
                                            )
                                            .child(
                                                view().pt(px(8.)).child(action(
                                                    "chat-confirm",
                                                    || tr("Codes match", "验证码一致，确认连接"),
                                                    move || {
                                                        if let Some(tx) = self.approval.replace(None) {
                                                            self.phase.set(Phase::Waiting);
                                                            let _ = tx.send(());
                                                        }
                                                    },
                                                )),
                                            )
                                    })),
                            )
                            .child(
                                view().w_full().items_center().child(link(
                                    "chat-cancel",
                                    || tr("Cancel", "取消"),
                                    move || self.disconnect(),
                                )),
                            )
                    }))
            )
    }

    fn index(self) -> impl IntoElement {
        let filtered = computed(move || {
            let query = self.query.with(|query| query.trim().to_lowercase());
            self.sessions.with(|rows| {
                rows.iter()
                    .filter(|session| {
                        query.is_empty()
                            || session.title.to_lowercase().contains(&query)
                            || session.agent.to_lowercase().contains(&query)
                    })
                    .cloned()
                    .collect::<Vec<Session>>()
            })
        });
        let selected_name = move || {
            if let Some(id) = self.new_agent.get() {
                self.agents
                    .with(|agents| {
                        agents
                            .iter()
                            .find(|agent| agent.id == id)
                            .map(|agent| agent.name.clone())
                    })
                    .unwrap_or_default()
            } else {
                self.agent.get().unwrap_or_default()
            }
        };
        view()
            .w_full()
            .flex_1()
            .px(px(16.))
            .pt(px(10.))
            .gap(px(12.))
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .pl(px(12.))
                    .pr(px(4.))
                    .py(px(4.))
                    .rounded(px(16.))
                    .bg(PANEL)
                    .border_1()
                    .border_color(MUTED.opacity(0.12))
                    .child(view().w(px(8.)).h(px(8.)).rounded_full().bg(GREEN))
                    .child(
                        text(move || self.workspace.get())
                            .flex_1()
                            .truncate()
                            .font_family("monospace")
                            .text_size(px(13.))
                            .text_color(INK),
                    )
                    .child(
                        button()
                            .test_id("chat-disconnect")
                            .h(px(36.))
                            .px(px(10.))
                            .rounded(px(10.))
                            .items_center()
                            .justify_center()
                            .hit_slop(EdgeInsets::all(px(4.)))
                            .bg(MUTED.opacity(0.10))
                            .active(|s| s.opacity(0.65))
                            .on_press(move || self.disconnect())
                            .child(
                                text(|| tr("Disconnect", "断开连接"))
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(MUTED),
                            ),
                    ),
            )
            .child(
                view()
                    .w_full()
                    .h(px(44.))
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .px(px(12.))
                    .rounded(px(16.))
                    .bg(PANEL)
                    .border_1()
                    .border_color(MUTED.opacity(0.12))
                    .child(icon(ICON_SEARCH, 18.0, MUTED))
                    .child(
                        input()
                            .test_id("chat-search")
                            .label(move || tr("Search sessions", "搜索会话"))
                            .placeholder(move || tr("Search sessions…", "搜索会话…"))
                            .value(move || self.query.get())
                            .on_change(move |value: &str| self.query.set(value.into()))
                            .flex_1()
                            .min_w(px(0.))
                            .h(px(42.))
                            .text_size(px(15.))
                            .text_color(INK),
                    ),
            )
            .child(when(
                move || self.truncated.get(),
                move || {
                    view().px(px(4.)).child(
                        text(|| tr("Recent sessions only", "仅显示最近会话"))
                            .text_size(px(12.))
                            .text_color(MUTED),
                    )
                },
            ))
            .child(
                scroll().flex_1().w_full().child(
                    view()
                        .w_full()
                        .rounded(px(22.))
                        .bg(PANEL)
                        .border_1()
                        .border_color(MUTED.opacity(0.12))
                        .p(px(6.))
                        .gap(px(2.))
                        .child(when(
                            move || filtered.with(Vec::is_empty),
                            move || {
                                view()
                                    .w_full()
                                    .items_center()
                                    .px(px(16.))
                                    .py(px(28.))
                                    .gap(px(6.))
                                    .child(
                                        text(move || {
                                            if self.sessions.with(Vec::is_empty) {
                                                tr("No sessions yet", "还没有会话")
                                            } else {
                                                tr("No matching sessions", "没有匹配的会话")
                                            }
                                        })
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_size(px(16.))
                                        .text_color(INK),
                                    )
                                    .child(
                                        text(move || {
                                            if self.sessions.with(Vec::is_empty) {
                                                tr("Start a new session below.", "点击下方按钮开始新会话。")
                                            } else {
                                                tr("Try a different search.", "换个关键词试试。")
                                            }
                                        })
                                        .text_size(px(13.))
                                        .text_color(MUTED),
                                    )
                            },
                        ))
                        .child(each(
                            filtered,
                            |s: &Session| s.id,
                            move |row, _| {
                                let id = row.get_untracked().id;
                                button()
                                    .test_id(&format!("chat-open-{id}"))
                                    .w_full()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(10.))
                                    .px(px(12.))
                                    .py(px(10.))
                                    .rounded(px(16.))
                                    .active(|s| s.bg(BLUE.opacity(0.06)))
                                    .on_press(move || self.request(Command::Open { session: id }))
                                    .child(
                                        view()
                                            .flex_1()
                                            .min_w(px(0.))
                                            .gap(px(4.))
                                            .child(
                                                text(move || row.get().title)
                                                    .truncate()
                                                    .text_size(px(16.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(INK),
                                            )
                                            .child(
                                                view()
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(6.))
                                                    .child(
                                                        view()
                                                            .w(px(7.))
                                                            .h(px(7.))
                                                            .rounded_full()
                                                            .bg(move || tint(row.get().status)),
                                                    )
                                                    .child(
                                                        text(move || row.get().agent)
                                                            .text_size(px(12.))
                                                            .text_color(MUTED),
                                                    )
                                                    .child(
                                                        text(move || status_label(row.get().status))
                                                            .text_size(px(12.))
                                                            .text_color(move || tint(row.get().status)),
                                                    )
                                                    .child(when(
                                                        move || row.get().pinned,
                                                        || {
                                                            view()
                                                                .px(px(6.))
                                                                .py(px(1.))
                                                                .rounded(px(6.))
                                                                .bg(BLUE.opacity(0.10))
                                                                .child(
                                                                    text(|| tr("Pinned", "已置顶"))
                                                                        .text_size(px(10.))
                                                                        .font_weight(FontWeight::SEMIBOLD)
                                                                        .text_color(BLUE),
                                                                )
                                                        },
                                                    )),
                                            ),
                                    )
                                    .child(icon(ICON_CHEVRON_RIGHT, 16.0, MUTED))
                            },
                        )),
                ),
            )
            .child(self.error_view())
            .child(
                when(move || !self.agents.with(Vec::is_empty), move || {
                    view()
                        .w_full()
                        .rounded(px(22.))
                        .bg(PANEL)
                        .border_1()
                        .border_color(MUTED.opacity(0.12))
                        .p(px(12.))
                        .gap(px(10.))
                        .child(
                            view()
                                .gap(px(6.))
                                .child(label(|| tr("New session agent", "新建会话智能体")))
                                .child(
                                    select()
                                        .items(move || {
                                            self.agents.with(|agents| {
                                                agents
                                                    .iter()
                                                    .map(|agent| {
                                                        SelectItem::new(
                                                            agent.id.clone(),
                                                            agent.name.clone(),
                                                        )
                                                    })
                                                    .collect::<Vec<_>>()
                                            })
                                        })
                                        .value(move || {
                                            self.new_agent
                                                .get()
                                                .or_else(|| {
                                                    let default = self.agent.get()?;
                                                    self.agents.with(|agents| {
                                                        agents
                                                            .iter()
                                                            .find(|agent| {
                                                                agent.name == default
                                                                    || agent.id == default
                                                            })
                                                            .map(|agent| agent.id.clone())
                                                    })
                                                })
                                                .map(SharedString::from)
                                        })
                                        .on_change(move |value: &Option<SharedString>| {
                                            if let Some(id) = value {
                                                self.new_agent.set(Some(id.to_string()));
                                            }
                                        })
                                        .disabled(move || self.pending.get())
                                        .accessibility_label(tr(
                                            "New session agent",
                                            "新建会话智能体",
                                        ))
                                        .item_class("rounded-[10px] focus:bg-accent")
                                        .popup_style(|s| {
                                            s.p(px(4.))
                                                .rounded(px(14.))
                                                .border_1()
                                                .border_color(MUTED.opacity(0.18))
                                                .bg(PANEL)
                                        })
                                        .render_item(|entry: &SelectEntry| {
                                            picker_item(
                                                format!("chat-agent-{}", entry.value),
                                                entry.title.to_string(),
                                            )
                                        })
                                        .trigger(picker_trigger(
                                            "chat-agent-trigger",
                                            move || selected_name(),
                                        )),
                                ),
                        )
                        .child(
                            button()
                                .test_id("chat-new")
                                .h(px(48.))
                                .w_full()
                                .rounded(px(16.))
                                .flex_row()
                                .items_center()
                                .justify_center()
                                .gap(px(8.))
                                .bg(BLUE_BUTTON)
                                .active(|s| s.opacity(0.78))
                                .on_press(move || self.create_session())
                                .child(icon(ICON_PLUS, 18.0, WHITE))
                                .child(
                                    text(move || {
                                        format!(
                                            "{}  ·  {}",
                                            tr("New session", "新建会话"),
                                            selected_name()
                                        )
                                    })
                                    .text_size(px(16.))
                                    .text_color(WHITE)
                                    .font_weight(FontWeight::SEMIBOLD),
                                )
                        )
                })
                .otherwise(move || {
                    view()
                        .w_full()
                        .rounded(px(22.))
                        .bg(PANEL)
                        .border_1()
                        .border_color(MUTED.opacity(0.12))
                        .px(px(16.))
                        .py(px(14.))
                        .child(label(|| request_error(Problem::NoAgent)))
                }),
            )
    }

    fn controls_panel(self) -> impl IntoElement {
        view()
            .w_full()
            .px(px(14.))
            .pt(px(8.))
            .child(
                view()
                    .w_full()
                    .rounded(px(14.))
                    .bg(PANEL)
                    .border_1()
                    .border_color(MUTED.opacity(0.16))
                    .p(px(12.))
                    .gap(px(10.))
                    .child(when(
                        move || self.controls.with(|c| !c.models.is_empty()),
                        move || {
                            view()
                                .gap(px(6.))
                                .child(label(|| tr("Model", "模型")))
                                .child(
                                    select()
                                        .items(move || {
                                            self.controls.with(|c| {
                                                c.models
                                                    .iter()
                                                    .map(|model| {
                                                        SelectItem::new(
                                                            model_value(model),
                                                            model.name.clone(),
                                                        )
                                                    })
                                                    .collect::<Vec<_>>()
                                            })
                                        })
                                        .value(move || {
                                            self.controls.with(|c| {
                                                c.model.as_ref().map(|model| {
                                                    SharedString::from(model_value(model))
                                                })
                                            })
                                        })
                                        .on_change(move |value: &Option<SharedString>| {
                                            let Some(value) = value else {
                                                return;
                                            };
                                            if let Some(model) = self.controls.with(|c| {
                                                c.models
                                                    .iter()
                                                    .find(|model| {
                                                        model_value(model) == value.as_str()
                                                    })
                                                    .cloned()
                                            }) {
                                                self.set_model(model);
                                            }
                                        })
                                        .disabled(move || self.pending.get())
                                        .accessibility_label(tr("Model", "模型"))
                                        .item_class("rounded-[10px] focus:bg-accent")
                                        .popup_style(|s| {
                                            s.p(px(4.))
                                                .rounded(px(14.))
                                                .border_1()
                                                .border_color(MUTED.opacity(0.18))
                                                .bg(PANEL)
                                        })
                                        .render_item(|entry: &SelectEntry| {
                                            let id = entry
                                                .value
                                                .split(':')
                                                .next()
                                                .unwrap_or_default()
                                                .to_owned();
                                            picker_item(
                                                format!("chat-model-{id}"),
                                                entry.title.to_string(),
                                            )
                                        })
                                        .trigger(picker_trigger(
                                            "chat-model-trigger",
                                            move || {
                                                self.controls.with(|c| {
                                                    c.model
                                                        .as_ref()
                                                        .map(|model| model.name.clone())
                                                        .unwrap_or_default()
                                                })
                                            },
                                        )),
                                )
                        },
                    ))
                    .child(when(
                        move || {
                            self.controls.with(|c| {
                                c.allow_default_effort || !c.effort_options.is_empty()
                            })
                        },
                        move || {
                            view()
                                .gap(px(6.))
                                .child(label(|| tr("Reasoning effort", "思考强度")))
                                .child(
                                    select()
                                        .items(move || {
                                            self.controls.with(|c| {
                                                let mut items = Vec::new();
                                                if c.allow_default_effort {
                                                    items.push(SelectItem::new(
                                                        DEFAULT_EFFORT,
                                                        tr("Default", "默认"),
                                                    ));
                                                }
                                                items.extend(c.effort_options.iter().map(
                                                    |option| {
                                                        SelectItem::new(
                                                            option.id.clone(),
                                                            option.name.clone(),
                                                        )
                                                    },
                                                ));
                                                items
                                            })
                                        })
                                        .value(move || {
                                            self.controls.with(|c| match &c.effort {
                                                Some(id) => Some(SharedString::from(id.clone())),
                                                None if c.allow_default_effort => {
                                                    Some(SharedString::from(DEFAULT_EFFORT))
                                                }
                                                None => None,
                                            })
                                        })
                                        .on_change(move |value: &Option<SharedString>| {
                                            let next = match value.as_deref() {
                                                Some(DEFAULT_EFFORT) | None => None,
                                                Some(id) => Some(id.to_owned()),
                                            };
                                            self.set_effort(next);
                                        })
                                        .disabled(move || self.pending.get())
                                        .accessibility_label(tr("Reasoning effort", "思考强度"))
                                        .item_class("rounded-[10px] focus:bg-accent")
                                        .popup_style(|s| {
                                            s.p(px(4.))
                                                .rounded(px(14.))
                                                .border_1()
                                                .border_color(MUTED.opacity(0.18))
                                                .bg(PANEL)
                                        })
                                        .render_item(|entry: &SelectEntry| {
                                            let test_id =
                                                if entry.value.as_ref() == DEFAULT_EFFORT {
                                                    "chat-effort-default".to_owned()
                                                } else {
                                                    format!("chat-effort-{}", entry.value)
                                                };
                                            picker_item(test_id, entry.title.to_string())
                                        })
                                        .trigger(picker_trigger(
                                            "chat-effort-trigger",
                                            move || {
                                                self.controls.with(|c| match &c.effort {
                                                    Some(id) => c
                                                        .effort_options
                                                        .iter()
                                                        .find(|option| option.id == *id)
                                                        .map(|option| option.name.clone())
                                                        .unwrap_or_else(|| id.clone()),
                                                    None => tr("Default", "默认").to_owned(),
                                                })
                                            },
                                        )),
                                )
                        },
                    ))
                    .child(when(
                        move || self.controls.with(|c| !c.permission_modes.is_empty()),
                        move || {
                            view()
                                .gap(px(6.))
                                .child(label(|| tr("Permissions", "权限模式")))
                                .child(
                                    select()
                                        .items(move || {
                                            self.controls.with(|c| {
                                                c.permission_modes
                                                    .iter()
                                                    .map(|mode| {
                                                        SelectItem::new(
                                                            mode.clone(),
                                                            permission_label(mode),
                                                        )
                                                    })
                                                    .collect::<Vec<_>>()
                                            })
                                        })
                                        .value(move || {
                                            self.controls.with(|c| {
                                                (!c.permission_mode.is_empty()).then(|| {
                                                    SharedString::from(c.permission_mode.clone())
                                                })
                                            })
                                        })
                                        .on_change(move |value: &Option<SharedString>| {
                                            if let Some(mode) = value {
                                                self.set_permission_mode(mode.to_string());
                                            }
                                        })
                                        .disabled(move || self.pending.get())
                                        .accessibility_label(tr("Permissions", "权限模式"))
                                        .item_class("rounded-[10px] focus:bg-accent")
                                        .popup_style(|s| {
                                            s.p(px(4.))
                                                .rounded(px(14.))
                                                .border_1()
                                                .border_color(MUTED.opacity(0.18))
                                                .bg(PANEL)
                                        })
                                        .render_item(|entry: &SelectEntry| {
                                            picker_item(
                                                format!("chat-permission-{}", entry.value),
                                                entry.title.to_string(),
                                            )
                                        })
                                        .trigger(picker_trigger(
                                            "chat-permission-trigger",
                                            move || {
                                                permission_label(
                                                    &self.controls.with(|c| {
                                                        c.permission_mode.clone()
                                                    }),
                                                )
                                            },
                                        )),
                                )
                        },
                    )),
            )
    }

    fn more_menu(self) -> impl IntoElement {
        menu()
            .presentation(MenuPresentation::Sheet)
            .backdrop_style(|s| {
                s.bg(AdaptiveColor::rgb(0x0f172a, 0x000000).opacity(0.36))
            })
            .popup_style(|s| {
                s.p(px(8.))
                    .pb_safe_area_plus(px(8.))
                    .rounded_t(px(24.))
                    .bg(PANEL)
                    .flex_col()
                    .gap(px(2.))
            })
            .trigger(
                button()
                    .test_id("chat-more")
                    .w(px(44.))
                    .h(px(44.))
                    .rounded_full()
                    .items_center()
                    .justify_center()
                    .active(|s| s.opacity(0.6))
                    .accessibility_label(move || Some(SharedString::from(tr("More", "更多"))))
                    .child(icon(ICON_MORE, 22.0, BLUE)),
            )
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(2.))
                    .child(self.menu_action(
                        "chat-rename",
                        move || tr("Rename", "重命名"),
                        false,
                        move || self.rename(),
                    ))
                    .child(self.menu_action(
                        "chat-pin",
                        move || {
                            if self.current.get().is_some_and(|s| s.pinned) {
                                tr("Unpin", "取消置顶")
                            } else {
                                tr("Pin", "置顶")
                            }
                        },
                        false,
                        move || self.pin_session(),
                    ))
                    .child(self.menu_action(
                        "chat-archive",
                        move || tr("Archive", "归档"),
                        false,
                        move || self.archive_session(),
                    ))
                    .child(
                        menu_separator()
                            .w_full()
                            .h(px(1.))
                            .my(px(4.))
                            .bg(MUTED.opacity(0.10)),
                    )
                    .child(self.menu_action(
                        "chat-delete",
                        move || tr("Delete", "删除"),
                        true,
                        move || self.delete_session(),
                    )),
            )
    }

    fn menu_action(
        self,
        id: &'static str,
        label: impl Fn() -> &'static str + 'static,
        destructive: bool,
        press: impl Fn() + 'static,
    ) -> impl IntoElement {
        menu_item()
            .test_id(id)
            .disabled(move || self.pending.get())
            .destructive(destructive)
            .on_select(press)
            .w_full()
            .h(px(48.))
            .flex_row()
            .items_center()
            .px(px(12.))
            .rounded(px(12.))
            .hover(|s| s.bg(MUTED.opacity(0.08)))
            .active(|s| s.opacity(0.65))
            .child(
                text(label)
                    .text_size(px(15.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if destructive { RED } else { INK }),
            )
    }

    fn queued_panel(self) -> impl IntoElement {
        when(move || !self.queued.get().is_empty(), move || {
            view().w_full().px(px(12.)).pt(px(6.)).child(
                view()
                    .w_full()
                    .rounded(px(20.))
                    .bg(PANEL)
                    .border_1()
                    .border_color(BLUE.opacity(0.16))
                    .px(px(14.))
                    .py(px(10.))
                    .gap(px(3.))
                    .child(
                        text(|| tr("Queued for next turn", "排队等待发送"))
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(BLUE),
                    )
                    .child(
                        text(move || self.queued.with(|queue| queue.join("\n")))
                            .selectable(true)
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .text_color(INK),
                    ),
            )
        })
    }

    fn session_sheet(self) -> impl IntoElement {
        view()
            .w_full()
            .bg(PAPER)
            .rounded_t(px(24.))
            .pb_safe_area_plus(px(4.))
            .gap(px(2.))
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .px(px(16.))
                    .pt(px(16.))
                    .pb(px(2.))
                    .child(
                        text(|| tr("Session controls", "会话控制"))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(17.))
                            .text_color(INK),
                    )
                    .child(
                        button()
                            .test_id("chat-sheet-done")
                            .h(px(44.))
                            .px(px(8.))
                            .items_center()
                            .justify_center()
                            .active(|s| s.opacity(0.65))
                            .on_press(move || self.sheet_open.set(false))
                            .child(
                                text(|| tr("Done", "完成"))
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(BLUE),
                            ),
                    ),
            )
            .child(when(
                move || {
                    self.capabilities.with(|c| c.controls)
                        && self.controls.with(|c| {
                            !c.models.is_empty()
                                || c.allow_default_effort
                                || !c.effort_options.is_empty()
                                || !c.permission_modes.is_empty()
                        })
                },
                move || self.controls_panel(),
            ))
    }

    fn conversation(self) -> impl IntoElement {
        let writable = move || {
            self.current
                .with(|s| s.as_ref().is_some_and(|s| s.writable))
        };
        let available = move || {
            if self.pending.get() {
                return false;
            }
            let state = self
                .current
                .with(|s| s.as_ref().map(|s| (s.writable, s.status)));
            match state {
                Some((true, Status::Idle)) => true,
                Some((true, Status::Running | Status::Approval)) => {
                    self.capabilities.with(|c| c.queue)
                }
                _ => false,
            }
        };
        let running = move || {
            self.current.with(|s| {
                s.as_ref().is_some_and(|s| {
                    matches!(s.status, Status::Running | Status::Approval)
                })
            })
        };
        let stoppable = move || self.capabilities.with(|c| c.stop) && running();
        let draft_empty = move || self.draft.with(|s| s.trim().is_empty());
        let send_enabled = move || available() && !draft_empty();
        let loading = move || {
            self.current
                .with(|s| s.as_ref().is_some_and(|s| s.status == Status::Loading))
        };
        let has_controls = move || {
            self.capabilities.with(|c| c.controls)
                && self.controls.with(|c| {
                    !c.models.is_empty()
                        || c.allow_default_effort
                        || !c.effort_options.is_empty()
                        || !c.permission_modes.is_empty()
                })
        };
        let session = self;
        view()
            .w_full()
            .flex_1()
            .child(when(
                move || self.truncated.get(),
                move || {
                    view().w_full().items_center().pt(px(6.)).child(
                        text(|| tr("Some message text was clipped.", "部分消息内容已截断。"))
                            .text_size(px(12.))
                            .text_color(MUTED),
                    )
                },
            ))
            .child(
                list(
                    move || self.messages.with(Vec::len),
                    move |at| {
                        // One memo per recycled row: a streaming update must not remount the whole list.
                        let row = computed(move || {
                            self.messages.with(|rows| rows.get(at.index()).cloned())
                        });
                        message_row(row, self.expanded)
                    },
                )
                .key_at(move |index| {
                    self.messages
                        .with(|rows| rows.get(index).map(message_id).unwrap_or_default())
                })
                .header(when(
                    move || self.loading_older.get() && self.pending.get(),
                    move || {
                        view().w_full().items_center().py(px(10.)).child(
                            text(|| tr("Loading earlier messages…", "正在加载更早消息…"))
                                .test_id("chat-history-loading")
                                .text_size(px(12.))
                                .text_color(MUTED),
                        )
                    },
                ))
                .on_load_more_at_start(move || self.load_older())
                .estimated_item_size(px(84.))
                .initial_scroll_at_end()
                .follow_end(px(96.))
                .follow_end_animated(self.follow_animated)
                .on_content_size_change(move |_: &Size<Points>| {
                    if !self.follow_animated.get_untracked()
                        && !self.messages.with_untracked(Vec::is_empty)
                    {
                        self.follow_animated.set(true);
                    }
                })
                .flex_1()
                .w_full()
                .empty(
                    view()
                        .w_full()
                        .items_center()
                        .px(px(28.))
                        .py(px(88.))
                        .gap(px(8.))
                        .child(
                            text(move || {
                                if loading() {
                                    tr("Loading conversation…", "正在加载会话…")
                                } else {
                                    tr("What can I help with?", "有什么可以帮你？")
                                }
                            })
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(24.))
                            .text_color(INK)
                            .text_center(),
                        )
                        .child(when(
                            move || !loading(),
                            move || {
                                text(|| {
                                    tr(
                                        "Send a message to start this session.",
                                        "发送消息，开始这次会话。",
                                    )
                                })
                                .text_size(px(14.))
                                .text_color(MUTED)
                                .text_center()
                            },
                        )),
                ),
            )
            .child(self.queued_panel())
            .child(self.approval_panel())
            .child(
                view()
                    .w_full()
                    .px(px(12.))
                    .pt(px(6.))
                    .gap(px(4.))
                    .child(when(
                        move || !self.error.get().is_empty(),
                        move || view().px(px(8.)).child(self.error_view()),
                    ))
                    .child(when(
                        move || !writable(),
                        move || {
                            view().w_full().items_center().py(px(8.)).child(
                                text(|| request_error(Problem::ReadOnly))
                                    .text_size(px(13.))
                                    .text_color(MUTED)
                                    .text_center(),
                            )
                        },
                    ))
                    .child(when(writable, move || {
                        view()
                            .flex_row()
                            .items_end()
                            .gap(px(2.))
                            .bg(PANEL)
                            .border_1()
                            .border_color(MUTED.opacity(0.18))
                            .rounded(px(26.))
                            .px(px(6.))
                            .py(px(6.))
                            .child(when(has_controls, move || {
                                button()
                                    .test_id("chat-controls")
                                    .w(px(44.))
                                    .h(px(44.))
                                    .rounded_full()
                                    .items_center()
                                    .justify_center()
                                    .bg(MUTED.opacity(0.10))
                                    .active(|s| s.opacity(0.65))
                                    .accessibility_label(move || {
                                        Some(SharedString::from(tr(
                                            "Session controls",
                                            "会话控制",
                                        )))
                                    })
                                    .on_press(move || {
                                        dismiss_keyboard();
                                        self.sheet_open.set(true);
                                    })
                                    .child(icon(ICON_SLIDERS, 20.0, MUTED))
                            }))
                            .child(
                                input()
                                    .test_id("chat-input")
                                    .label(move || tr("Message", "消息"))
                                    .placeholder(move || {
                                        if running() && self.capabilities.with(|c| c.queue) {
                                            tr(
                                                "Queue next message…",
                                                "输入下一条消息，当前回复结束后发送…",
                                            )
                                        } else {
                                            tr("Message the agent…", "给智能体发消息…")
                                        }
                                    })
                                    .value(move || self.draft.get())
                                    .on_change(move |s: &str| self.set_draft(s.into()))
                                    .on_content_size_change(move |size: &Size<Points>| {
                                        let height =
                                            (size.height.min(px(108.)) + px(20.)).max(px(44.));
                                        self.composer_height.set(height);
                                    })
                                    .readonly(move || self.pending.get())
                                    .multiline(true)
                                    .flex_1()
                                    .min_w(px(0.))
                                    .h(move || self.composer_height.get())
                                    .px(px(4.))
                                    .py(px(10.))
                                    .text_color(INK)
                                    .text_size(px(16.))
                                    .line_height(px(22.)),
                            )
                            .child(when(move || stoppable() && draft_empty(), move || {
                                button()
                                    .test_id("chat-stop")
                                    .w(px(44.))
                                    .h(px(44.))
                                    .rounded_full()
                                    .items_center()
                                    .justify_center()
                                    .bg(INK)
                                    .active(|s| s.opacity(0.72))
                                    .accessibility_label(move || Some(SharedString::from(tr("Stop", "停止"))))
                                    .on_press(move || self.stop())
                                    .child(icon(ICON_STOP, 18.0, PAPER))
                            }))
                            .child(when(move || !(stoppable() && draft_empty()), move || {
                                button()
                                    .test_id("chat-send")
                                    .w(px(44.))
                                    .h(px(44.))
                                    .rounded_full()
                                    .items_center()
                                    .justify_center()
                                    .disabled(move || !send_enabled())
                                    .bg(move || {
                                        if send_enabled() {
                                            BLUE_BUTTON
                                        } else {
                                            MUTED.opacity(0.18)
                                        }
                                    })
                                    .active(|s| s.opacity(0.75))
                                    .accessibility_label(move || Some(SharedString::from(tr("Send", "发送"))))
                                    .on_press(move || self.send())
                                    .child(icon(
                                        ICON_ARROW_UP,
                                        20.0,
                                        move || if send_enabled() { WHITE } else { MUTED },
                                    ))
                            }))
                    })),
            )
            .child(
                sheet()
                    .open(move || Some(session.sheet_open.get()))
                    .on_open_change(move |event: &SheetEvent| {
                        if let SheetEvent::OpenChange(open, _) = event {
                            session.sheet_open.set(*open);
                        }
                    })
                    .close_on_swipe(true)
                    .accessibility_label(tr("Session controls", "会话控制"))
                    .backdrop_style(|s| {
                        s.bg(AdaptiveColor::rgb(0x0f172a, 0x000000).opacity(0.36))
                    })
                    .child(session.session_sheet()),
            )
    }
}

const BLUE_BUTTON: AdaptiveColor = AdaptiveColor::rgb(0x3455d9, 0x435fd5);
const AMBER: AdaptiveColor = AdaptiveColor::rgb(0x9a5b00, 0xf2c14e);
const DEFAULT_EFFORT: &str = "__default__";

fn model_value(model: &ModelOption) -> String {
    format!("{}:{}", model.id, model.provider.clone().unwrap_or_default())
}

fn picker_trigger(id: &'static str, value: impl Fn() -> String + 'static) -> impl IntoElement {
    view()
        .test_id(id)
        .h(px(44.))
        .px(px(12.))
        .rounded(px(12.))
        .border_1()
        .border_color(MUTED.opacity(0.20))
        .bg(PANEL)
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .child(text(value).truncate().text_size(px(14.)).text_color(INK))
        .child(icon(ICON_CHEVRON_DOWN, 16.0, MUTED))
}

fn picker_item(test_id: String, label: String) -> AnyElement {
    view()
        .test_id(&test_id)
        .w_full()
        .px(px(10.))
        .py(px(9.))
        .child(text(label).text_size(px(14.)).text_color(INK))
        .into_element()
}

fn permission_label(mode: &str) -> String {
    match mode {
        "ask" => tr("Ask before tools", "工具前询问").to_owned(),
        "full-access" => tr("Full access", "完全访问").to_owned(),
        other => other.to_owned(),
    }
}

fn markdown_options() -> MarkdownOptions {
    let mut options = MarkdownOptions::default();
    options.math = false;
    options.html = false;
    options
}

fn tool_status_color(status: ToolStatus) -> AdaptiveColor {
    match status {
        ToolStatus::Running => BLUE,
        ToolStatus::AwaitingPermission => AMBER,
        ToolStatus::Denied | ToolStatus::Failed => RED,
        ToolStatus::Done => GREEN,
        ToolStatus::Interrupted => MUTED,
    }
}

fn message_row(
    row: Memo<Option<Message>>,
    expanded: Signal<HashSet<u64>>,
) -> impl IntoElement {
    let kind = computed(move || row.with(|item| item.as_ref().map(MessageKind::of)));
    view()
        .w_full()
        .px(px(16.))
        .py(px(6.))
        .child(dynamic(move || match kind.get() {
            Some(MessageKind::User) => view()
                .w_full()
                .flex_row()
                .justify_end()
                .child(
                    text(move || match row.get() {
                        Some(Message::User { text, .. }) => text,
                        _ => String::new(),
                    })
                    .selectable(true)
                    .text_size(px(16.))
                    .line_height(px(23.))
                    .text_color(INK)
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(20.))
                    .bg(BLUE.opacity(0.10))
                    .max_w(Percentage(0.82)),
                )
                .into_element(),
            Some(MessageKind::Assistant) => view()
                .w_full()
                .child(
                    nsh_base::text_view()
                        .w_full()
                        .markdown(move || match row.get() {
                            Some(Message::Assistant { text, .. }) => {
                                Some(SharedString::from(text))
                            }
                            _ => None,
                        })
                        .options(markdown_options())
                        .selectable(true)
                        .text_color(INK)
                        .text_size(px(16.))
                        .line_height(px(24.))
                        .code_block_actions(vec![TextViewCodeAction::new("copy")]),
                )
                .into_element(),
            Some(MessageKind::Thinking) => {
                let open = computed(move || {
                    row.with(|item| match item {
                        Some(Message::Thinking { id, .. }) => {
                            expanded.with(|ids| ids.contains(id))
                        }
                        _ => false,
                    })
                });
                view()
                    .w_full()
                    .pl(px(2.))
                    .child(
                        collapsible()
                            .open(move || open.get())
                            .reveal(true)
                            .content(
                                view()
                                    .w_full()
                                    .pt(px(4.))
                                    .pl(px(10.))
                                    .border_l_1()
                                    .border_color(MUTED.opacity(0.35))
                                    .child(
                                        text(move || match row.get() {
                                            Some(Message::Thinking { text, .. }) => text,
                                            _ => String::new(),
                                        })
                                        .selectable(true)
                                        .text_size(px(13.))
                                        .line_height(px(19.))
                                        .text_color(MUTED),
                                    ),
                            )
                            .child(
                                button()
                                    .test_id("chat-thinking")
                                    .w_full()
                                    .h(px(40.))
                                    .rounded(px(8.))
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.))
                                    .expanded(move || Some(open.get()))
                                    .accessibility_label(move || {
                                        Some(SharedString::from(match row.get() {
                                            Some(Message::Thinking {
                                                streaming,
                                                duration_ms,
                                                ..
                                            }) => thinking_label(streaming, duration_ms),
                                            _ => String::new(),
                                        }))
                                    })
                                    .active(|s| s.opacity(0.6))
                                    .on_press(move || {
                                        let Some(id) = row.with_untracked(|item| match item {
                                            Some(Message::Thinking { id, .. }) => Some(*id),
                                            _ => None,
                                        }) else {
                                            return;
                                        };
                                        expanded.update(|ids| {
                                            if !ids.remove(&id) {
                                                ids.insert(id);
                                            }
                                        });
                                    })
                                    .child(
                                        text(move || match row.get() {
                                            Some(Message::Thinking {
                                                streaming,
                                                duration_ms,
                                                ..
                                            }) => thinking_label(streaming, duration_ms),
                                            _ => String::new(),
                                        })
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(MUTED),
                                    )
                                    .child(dynamic(move || {
                                        icon(
                                            if open.get() {
                                                ICON_CHEVRON_DOWN
                                            } else {
                                                ICON_CHEVRON_RIGHT
                                            },
                                            14.0,
                                            MUTED,
                                        )
                                        .into_element()
                                    })),
                            ),
                    )
                    .into_element()
            }
            Some(MessageKind::Tool) => {
                let open = computed(move || {
                    row.with(|item| match item {
                        Some(Message::Tool { id, .. }) => expanded.with(|ids| ids.contains(id)),
                        _ => false,
                    })
                });
                let has_output = computed(move || {
                    row.with(|item| match item {
                        Some(Message::Tool {
                            output: Some(output),
                            ..
                        }) => !output.trim().is_empty(),
                        _ => false,
                    })
                });
                view()
                    .w_full()
                    .rounded(px(14.))
                    .bg(MUTED.opacity(0.06))
                    .border_1()
                    .border_color(MUTED.opacity(0.12))
                    .px(px(12.))
                    .py(px(5.))
                    .child(
                        collapsible()
                            .open(move || open.get())
                            .reveal(true)
                            .content(
                                view()
                                    .w_full()
                                    .pb(px(4.))
                                    .pl(px(10.))
                                    .border_l_1()
                                    .border_color(MUTED.opacity(0.35))
                                    .child(
                                        text(move || match row.get() {
                                            Some(Message::Tool { output, .. }) => {
                                                output.unwrap_or_default()
                                            }
                                            _ => String::new(),
                                        })
                                        .selectable(true)
                                        .font_family("monospace")
                                        .text_size(px(12.))
                                        .line_height(px(18.))
                                        .text_color(MUTED),
                                    ),
                            )
                            .child(
                                button()
                                    .test_id("chat-tool")
                                    .w_full()
                                    .min_h(px(36.))
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(10.))
                                    .expanded(move || Some(open.get()))
                                    .active(|s| s.opacity(0.6))
                                    .on_press(move || {
                                        if !has_output.with_untracked(|has| *has) {
                                            return;
                                        }
                                        let Some(id) = row.with_untracked(|item| match item {
                                            Some(Message::Tool { id, .. }) => Some(*id),
                                            _ => None,
                                        }) else {
                                            return;
                                        };
                                        expanded.update(|ids| {
                                            if !ids.remove(&id) {
                                                ids.insert(id);
                                            }
                                        });
                                    })
                                    .child(
                                        text(move || match row.get() {
                                            Some(Message::Tool { name, summary, .. }) => {
                                                if summary.is_empty() {
                                                    name
                                                } else {
                                                    format!("{name} · {summary}")
                                                }
                                            }
                                            _ => String::new(),
                                        })
                                        .flex_1()
                                        .truncate()
                                        .font_family("monospace")
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_size(px(12.))
                                        .text_color(INK),
                                    )
                                    .child(
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(6.))
                                            .child(
                                                text(move || match row.get() {
                                                    Some(Message::Tool { status, .. }) => {
                                                        tool_status_label(status)
                                                    }
                                                    _ => "",
                                                })
                                                .text_size(px(12.))
                                                .text_color(move || match row.get() {
                                                    Some(Message::Tool { status, .. }) => {
                                                        tool_status_color(status)
                                                    }
                                                    _ => MUTED,
                                                }),
                                            )
                                            .child(when(
                                                move || has_output.get(),
                                                move || {
                                                    dynamic(move || {
                                                        icon(
                                                            if open.get() {
                                                                ICON_CHEVRON_DOWN
                                                            } else {
                                                                ICON_CHEVRON_RIGHT
                                                            },
                                                            14.0,
                                                            MUTED,
                                                        )
                                                        .into_element()
                                                    })
                                                },
                                            )),
                                    ),
                            ),
                    )
                    .into_element()
            }
            Some(MessageKind::Notice) => view()
                .w_full()
                .child(
                    text(move || match row.get() {
                        Some(Message::Notice { text, .. }) => text,
                        _ => String::new(),
                    })
                    .selectable(true)
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(move || match row.get() {
                        Some(Message::Notice { tone, .. }) => match tone {
                            NoticeTone::Info => MUTED,
                            NoticeTone::Warning => AMBER,
                            NoticeTone::Error => RED,
                        },
                        _ => MUTED,
                    }),
                )
                .into_element(),
            None => view().into_element(),
        }))
}

fn tint(status: Status) -> AdaptiveColor {
    match status {
        Status::Idle => MUTED,
        Status::Running => GREEN,
        Status::Loading => BLUE,
        Status::Approval => RED,
    }
}
fn label(name: impl Fn() -> &'static str + 'static) -> impl IntoElement {
    text(name).text_size(px(14.)).text_color(MUTED)
}
fn action<S: Into<SharedString> + 'static>(
    id: &'static str,
    name: impl Fn() -> S + 'static,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .test_id(id)
        .h(px(50.))
        .w_full()
        .rounded(px(14.))
        .items_center()
        .justify_center()
        .bg(BLUE_BUTTON)
        .active(|s| s.opacity(0.78))
        .on_press(press)
        .child(
            text(move || name().into())
                .text_size(px(16.))
                .text_color(WHITE)
                .font_weight(FontWeight::SEMIBOLD),
        )
}
fn link(
    id: &'static str,
    name: impl Fn() -> &'static str + 'static,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .test_id(id)
        .h(px(44.))
        .items_center()
        .justify_center()
        .active(|s| s.opacity(0.65))
        .on_press(press)
        .child(
            text(name)
                .text_size(px(15.))
                .text_color(BLUE)
                .font_weight(FontWeight::MEDIUM),
        )
}

const ICON_ARROW_UP: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 19V5"/><path d="m5 12 7-7 7 7"/></svg>"#;
const ICON_STOP: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="7" y="7" width="10" height="10" rx="2.5" fill="currentColor"/></svg>"#;
const ICON_SLIDERS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M4 7h9"/><path d="M17 7h3"/><circle cx="15" cy="7" r="2"/><path d="M4 17h3"/><path d="M11 17h9"/><circle cx="9" cy="17" r="2"/></svg>"#;
const ICON_CHEVRON_DOWN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#;
const ICON_CHEVRON_RIGHT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 6 6 6-6 6"/></svg>"#;
const ICON_SEARCH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/></svg>"#;
const ICON_PLUS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M12 5v14"/><path d="M5 12h14"/></svg>"#;
const ICON_MORE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><circle cx="5" cy="12" r="1.9"/><circle cx="12" cy="12" r="1.9"/><circle cx="19" cy="12" r="1.9"/></svg>"#;

fn icon(
    markup: &'static str,
    size: f32,
    color: impl IntoReactive<AdaptiveColor> + 'static,
) -> impl IntoElement {
    svg(ImageSrc::svg_markup(markup))
        .w(px(size))
        .h(px(size))
        .text_color(color)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::EngineConfig;
    use nsh_testing::Headless;

    #[component]
    fn ThinkingFixture() -> impl IntoElement {
        let messages = signal(vec![Message::Thinking {
            id: 7,
            text: "hidden thought".into(),
            streaming: false,
            duration_ms: Some(1200),
        }]);
        let open = signal(HashSet::new());
        let row = computed(move || messages.with(|rows| rows.first().cloned()));
        view().child(message_row(row, open))
    }

    #[component]
    fn ToolFixture() -> impl IntoElement {
        let messages = signal(vec![Message::Tool {
            id: 11,
            name: "bash".into(),
            summary: "ls".into(),
            status: ToolStatus::Done,
            output: Some("hidden output".into()),
        }]);
        let expanded = signal(HashSet::new());
        let row = computed(move || messages.with(|rows| rows.first().cloned()));
        view().child(message_row(row, expanded))
    }

    #[test]
    fn tool_row_is_collapsed_until_pressed() {
        let mut app = Headless::start(EngineConfig::new(nsh_testing::windowed_root::<
            ToolFixture,
        >()))
        .unwrap();
        app.wait_for("bash · ls").unwrap();
        assert!(
            !app.screen()
                .texts()
                .iter()
                .any(|text| text.contains("hidden output"))
        );
        app.press("id:chat-tool").unwrap();
        app.wait_for("hidden output").unwrap();
        app.press("id:chat-tool").unwrap();
        app.wait_for_gone("hidden output", Duration::from_secs(2))
            .unwrap();
    }

    #[test]
    fn thinking_row_is_collapsed_until_pressed() {
        let mut app = Headless::start(EngineConfig::new(nsh_testing::windowed_root::<
            ThinkingFixture,
        >()))
        .unwrap();
        app.wait_for("Thought for 1s").unwrap();
        assert!(
            !app.screen()
                .texts()
                .iter()
                .any(|text| text.contains("hidden thought"))
        );
        app.press("id:chat-thinking").unwrap();
        app.wait_for("hidden thought").unwrap();
        app.press("id:chat-thinking").unwrap();
        app.wait_for_gone("hidden thought", Duration::from_secs(2))
            .unwrap();
    }
}
