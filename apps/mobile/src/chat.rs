//! Foreground session client. The desktop owns session identity, prompts and history.
use super::*;
use crate::i18n::{
    link_error, request_error, status_label, thinking_label, tool_status_label,
};
use nsh_base::text_view::{MarkdownOptions, TextViewCodeAction};
use nsh_core::notifications::{Notification, NotificationPermission};
use nsh_core::storage::Storage;
use probe::{
    app::{
        Capabilities, Command, Decision, Interaction, MAX_PROMPT_BYTES, Message, NoticeTone,
        Problem, Query, Session, Status, ToolStatus, Update, View,
    },
    sessions::{self, Credentials},
};
use std::collections::BTreeMap;
use std::sync::Arc;
use tokio::sync::{Notify, mpsc};

const LINK_KEY: &str = "session_link_v1";
const PUSH_TOKEN_KEY: &str = "push_token_v1";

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
    interaction: Signal<Option<Interaction>>,
    capabilities: Signal<Capabilities>,
    has_more: Signal<bool>,
    truncated: Signal<bool>,
    pending: Signal<bool>,
    error: Signal<String>,
    draft: Signal<String>,
    drafts: Stored<std::collections::HashMap<u64, String>>,
    saved: Stored<Option<Credentials>>,
    push_token: Signal<String>,
    push_tx: Stored<Option<mpsc::UnboundedSender<String>>>,
    wake: Stored<Arc<Notify>>,
    notice: Stored<Option<u64>>,
    pending_open: Stored<Option<u64>>,
    started: Stored<bool>,
}

impl Chat {
    pub(super) fn new(address: Signal<String>) -> Self {
        let saved = load_link();
        if let Some(credentials) = &saved {
            address.set(credentials.url.clone());
        }
        let phase = if saved.is_some() {
            Phase::Reconnecting
        } else {
            Phase::Offline
        };
        Self {
            owner: Owner::current(),
            address,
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
            interaction: signal(None),
            capabilities: signal(Capabilities::default()),
            has_more: signal(false),
            truncated: signal(false),
            pending: signal(false),
            error: signal(String::new()),
            draft: signal(String::new()),
            drafts: stored(Default::default()),
            saved: stored(saved),
            push_token: signal(load_push_token()),
            push_tx: stored(None),
            wake: stored(Arc::new(Notify::new())),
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

    async fn wait_retry(self, delay: Duration, stop: &mut oneshot::Receiver<()>) -> bool {
        let wake = self.wake.with(|wake| wake.clone());
        let notified = wake.notified();
        tokio::pin!(notified);
        tokio::select! {
            biased;
            _ = &mut *stop => false,
            _ = &mut notified => true,
            _ = tokio::time::sleep(delay) => true,
        }
    }

    fn resume(self) {
        let Some(credentials) = self.saved.with(|saved| saved.as_ref().cloned()) else {
            self.phase.set(Phase::Offline);
            return;
        };
        let (cancel, rx) = oneshot::channel();
        self.cancel.replace(Some(cancel));
        self.phase.set(Phase::Reconnecting);
        self.error.set(String::new());
        self.ensure_notification_permission();
        self.owner.run(|| {
            spawn(async move {
                let mut stop = rx;
                self.drive(None, credentials, &mut stop).await;
            });
        });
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
        self.current.set(None);
        self.sessions.set(Vec::new());
        self.messages.set(Vec::new());
        self.interaction.set(None);
        self.capabilities.set(Capabilities::default());
        self.has_more.set(false);
        self.truncated.set(false);
        self.agent.set(None);
        self.draft.set(String::new());
        self.drafts.with(|drafts| drafts.clear());
    }

    async fn finish_stopped(self, credentials: Option<&Credentials>) {
        self.approval.replace(None);
        self.cancel.replace(None);
        self.commands.replace(None);
        self.saved.replace(None);
        forget_link();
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
        self.reset_view();
        self.workspace.set(String::new());
        self.pending.set(false);
        self.phase.set(Phase::Offline);
        self.error.set(link_error(err).to_owned());
    }

    async fn drive(
        self,
        initial: Option<sessions::Phone>,
        credentials: Credentials,
        stop: &mut oneshot::Receiver<()>,
    ) {
        let mut pending = initial;
        let mut retry = Duration::from_millis(500);
        loop {
            let mut link = match pending.take() {
                Some(link) => link,
                None => {
                    let attempt = tokio::select! {
                        biased;
                        _ = &mut *stop => {
                            self.finish_stopped(Some(&credentials)).await;
                            return;
                        }
                        attempt = sessions::phone_resume(&credentials) => attempt,
                    };
                    match attempt {
                        Ok(link) => link,
                        Err(err) if is_permanent(err) => {
                            self.expire(err);
                            return;
                        }
                        Err(_) => {
                            self.phase.set(Phase::Reconnecting);
                            if !self.wait_retry(retry, stop).await {
                                self.finish_stopped(Some(&credentials)).await;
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
                ServeEnd::Failed(_) => {
                    self.phase.set(Phase::Reconnecting);
                    self.commands.replace(None);
                    self.pending.set(false);
                    drop(link);
                    if !self.wait_retry(retry, stop).await {
                        self.finish_stopped(Some(&credentials)).await;
                        return;
                    }
                    retry = next_retry(retry);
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
                            self.draft.set(String::new());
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
        match view {
            View::Sessions {
                workspace,
                agent,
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
                self.sessions.set(sessions);
                self.capabilities.set(capabilities);
                self.interaction.set(None);
                if let Some(session) = self.current.get_untracked() {
                    let text = self.draft.get_untracked();
                    if !text.is_empty() {
                        self.drafts.with(|drafts| {
                            drafts.insert(session.id, text);
                        });
                    }
                    self.draft.set(String::new());
                }
                self.current.set(None);
                self.messages.set(Vec::new());
                self.has_more.set(false);
                self.truncated.set(truncated);
                self.phase.set(Phase::Online);
            }
            View::Conversation {
                session,
                messages,
                interaction,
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
                let previous = self.current.with_untracked(|v| v.as_ref().map(|s| s.id));
                if previous != Some(session.id) {
                    self.draft.set(
                        self.drafts
                            .with(|drafts| drafts.remove(&session.id).unwrap_or_default()),
                    );
                    self.messages.set(messages);
                    self.has_more.set(has_more);
                    self.truncated.set(truncated);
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
                    self.has_more.set(false);
                    self.interaction.set(None);
                    self.draft.set(String::new());
                    self.sessions.set(Vec::new());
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
        if !s.writable || s.status != Status::Idle {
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
            .h(px(42.))
            .rounded(px(12.))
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
            .px(px(14.))
            .pt(px(8.))
            .child(when(
                move || self.interaction.with(Option::is_some),
                move || {
                    view()
                        .w_full()
                        .rounded(px(16.))
                        .bg(PANEL)
                        .border_1()
                        .border_color(RED.opacity(0.25))
                        .p(px(12.))
                        .gap(px(8.))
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

    pub(super) fn screen(self, diagnostics: Signal<bool>) -> impl IntoElement {
        view().flex_1().w_full().items_center().child(
            view()
                .w_full()
                .flex_1()
                .max_w(px(620.))
                .pb_safe_area_plus(px(10.))
                .child(when(
                    move || self.phase.get() != Phase::Online,
                    move || self.pairing(diagnostics),
                ))
                .child(when(
                    move || self.phase.get() == Phase::Online,
                    move || {
                        view()
                            .flex_1()
                            .w_full()
                            .child(when(
                                move || self.current.with(Option::is_none),
                                move || self.index(),
                            ))
                            .child(when(
                                move || self.current.with(Option::is_some),
                                move || self.conversation(),
                            ))
                    },
                )),
        )
    }

    fn pairing(self, diagnostics: Signal<bool>) -> impl IntoElement {
        let idle = move || self.phase.get() == Phase::Offline;
        let resuming = move || self.saved.with(|saved| saved.is_some());
        scroll().flex_1().w_full().keyboard_taps(KeyboardTaps::Handled).keyboard_dismiss_mode(KeyboardDismissMode::OnDrag)
            .child(view().w_full().px(px(22.)).pt(px(28.)).gap(px(18.))
                .child(text("NATIVE AGENT  /  NSH").font_family("monospace").text_size(px(12.)).text_color(BLUE))
                .child(text(move || tr("Connect desktop", "连接桌面")).text_size(px(31.)).font_weight(FontWeight::BOLD).text_color(INK))
                .child(when(move || idle() && !resuming(), move || {
                    view().gap(px(14.))
                        .child(text(move || tr("Open a project on your computer. In Settings → Mobile test, create and copy a session invitation.", "在电脑上打开项目，前往「设置 → 手机联测」，生成并复制会话邀请。" )).text_size(px(16.)).line_height(px(24.)).text_color(MUTED))
                        .child(view().rounded(px(16.)).bg(PANEL).px(px(16.)).py(px(14.)).gap(px(7.))
                            .child(label(|| tr("Relay address", "中继地址")))
                            .child(input().test_id("chat-relay").label(move || tr("Relay address", "中继地址"))
                                .value(move || self.address.get()).on_change(move |s: &str| self.address.set(s.into()))
                                .keyboard_type(KeyboardType::Url).auto_capitalize(AutoCapitalize::None).auto_correct(false)
                                .h(px(44.)).text_size(px(14.)).font_family("monospace").text_color(INK).border_b_1().border_color(MUTED.opacity(0.2)))
                            .child(view().flex_row().items_center().justify_between()
                                .child(label(|| tr("Session invitation", "会话邀请")))
                                .child(link("chat-paste", || tr("Paste", "粘贴"), move || {
                                    let answer = clipboard_text();
                                    self.owner.run(|| { spawn(async move {
                                        let pasted = answer.await;
                                        if !idle() || diagnostics.get_untracked() { return; }
                                        if sessions::is_session_invitation(&pasted) {
                                            self.invitation.set(pasted.trim().to_owned());
                                            self.error.set(String::new());
                                        } else {
                                            self.invitation.set(String::new());
                                            self.error.set(crate::i18n::invitation_error(&pasted).into());
                                        }
                                    }); });
                                })))
                            .child(input().test_id("chat-invite").label(move || tr("Session invitation", "会话邀请"))
                                .placeholder(move || tr("Paste chat1:… from your desktop", "粘贴以 chat1: 开头的邀请"))
                                .masked(true).auto_correct(false).auto_capitalize(AutoCapitalize::None).max_length(256)
                                .value(move || self.invitation.get()).on_change(move |s: &str| { self.invitation.set(s.into()); self.error.set(String::new()); })
                                .on_submit(move |_: &str| self.connect()).h(px(44.)).text_color(INK).text_size(px(16.))))
                        .child(action("chat-connect", || tr("Connect", "连接"), move || self.connect()))
                        .child(self.error_view())
                        .child(link("show-diagnostics", || tr("Test connection only", "仅测试连接"), move || { self.invitation.set(String::new()); diagnostics.set(true); }))
                }))
                .child(when(move || !idle() && resuming(), move || {
                    view().gap(px(14.))
                        .child(text(move || match self.phase.get() {
                            Phase::Reconnecting => tr("Reconnecting to your desktop…", "正在重新连接桌面端…"),
                            _ => tr("Connecting…", "正在连接…"),
                        }).text_size(px(16.)).text_color(MUTED))
                        .child(label(|| tr(
                            "This pairing stays on this phone and reconnects automatically.",
                            "此配对保存在手机上，网络恢复后会自动重连。",
                        )))
                        .child(link("chat-forget", || tr("Forget this desktop", "忘记此桌面端"), move || self.disconnect()))
                }))
                .child(when(move || !idle() && !resuming(), move || {
                    view().gap(px(14.))
                        .child(text(move || match self.phase.get() {
                            Phase::Verify(_) => tr("Compare this code with your desktop. Confirm on both devices only if they match.", "请与桌面核对验证码，仅在一致时于两端确认。"),
                            Phase::Waiting => tr("Waiting for desktop confirmation…", "等待桌面端确认…"),
                            _ => tr("Connecting…", "正在连接…"),
                        }).text_size(px(16.)).text_color(MUTED))
                        .child(when(move || matches!(self.phase.get(), Phase::Verify(_)), move || {
                            view().gap(px(20.))
                                .child(text(move || match self.phase.get() { Phase::Verify(code) => code, _ => String::new() })
                                    .test_id("chat-code").font_family("monospace").font_weight(FontWeight::BOLD).text_size(px(36.)).text_color(INK).text_center().py(px(20.)))
                                .child(action("chat-confirm", || tr("Codes match", "验证码一致，确认连接"), move || {
                                    if let Some(tx) = self.approval.replace(None) { self.phase.set(Phase::Waiting); let _ = tx.send(()); }
                                }))
                        }))
                        .child(link("chat-cancel", || tr("Cancel", "取消"), move || self.disconnect()))
                }))
            )
    }

    fn index(self) -> impl IntoElement {
        view()
            .w_full()
            .flex_1()
            .px(px(20.))
            .gap(px(10.))
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(10.))
                    .child(view().w(px(8.)).h(px(8.)).rounded_full().bg(GREEN))
                    .child(
                        text(move || self.workspace.get())
                            .flex_1()
                            .truncate()
                            .font_family("monospace")
                            .text_size(px(14.))
                            .text_color(INK),
                    )
                    .child(link(
                        "chat-disconnect",
                        || tr("Disconnect", "断开连接"),
                        move || self.disconnect(),
                    )),
            )
            .child(
                text(move || tr("Sessions", "会话"))
                    .test_id("chat-sessions")
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(31.))
                    .text_color(INK),
            )
            .child(when(
                move || self.truncated.get(),
                move || label(|| tr("Recent sessions only", "仅显示最近会话")),
            ))
            .child(
                scroll().flex_1().w_full().child(
                    view()
                        .w_full()
                        .rounded(px(16.))
                        .bg(PANEL)
                        .child(when(
                            move || self.sessions.with(Vec::is_empty),
                            move || {
                                text(move || {
                                    tr(
                                        "No sessions yet. Start one below.",
                                        "还没有会话，点击下方按钮开始。",
                                    )
                                })
                                .p(px(20.))
                                .text_color(MUTED)
                            },
                        ))
                        .child(each(
                            self.sessions,
                            |s: &Session| s.id,
                            move |row, _| {
                                let id = row.get_untracked().id;
                                button()
                                    .test_id(&format!("chat-open-{id}"))
                                    .w_full()
                                    .px(px(15.))
                                    .py(px(14.))
                                    .gap(px(5.))
                                    .border_b_1()
                                    .border_color(MUTED.opacity(0.13))
                                    .active(|s| s.bg(BLUE.opacity(0.08)))
                                    .on_press(move || self.request(Command::Open { session: id }))
                                    .child(
                                        text(move || row.get().title)
                                            .truncate()
                                            .text_size(px(17.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(INK),
                                    )
                                    .child(
                                        view()
                                            .flex_row()
                                            .gap(px(10.))
                                            .items_center()
                                            .child(
                                                text(move || row.get().agent)
                                                    .text_size(px(13.))
                                                    .text_color(MUTED),
                                            )
                                            .child(
                                                text(move || status_label(row.get().status))
                                                    .text_size(px(13.))
                                                    .text_color(move || tint(row.get().status)),
                                            ),
                                    )
                            },
                        )),
                ),
            )
            .child(self.error_view())
            .child(when(
                move || self.agent.get().is_some(),
                move || {
                    action(
                        "chat-new",
                        move || {
                            format!(
                                "＋  {}  ·  {}",
                                tr("New session", "新建会话"),
                                self.agent.get().unwrap_or_default()
                            )
                        },
                        move || self.request(Command::New {}),
                    )
                },
            ))
            .child(when(
                move || self.agent.get().is_none(),
                move || label(|| request_error(Problem::NoAgent)),
            ))
    }

    fn conversation(self) -> impl IntoElement {
        let writable = move || {
            self.current
                .with(|s| s.as_ref().is_some_and(|s| s.writable))
        };
        let available = move || {
            !self.pending.get()
                && self.current.with(|s| {
                    s.as_ref()
                        .is_some_and(|s| s.writable && s.status == Status::Idle)
                })
        };
        view()
            .w_full()
            .flex_1()
            .child(
                view()
                    .w_full()
                    .px(px(16.))
                    .py(px(8.))
                    .bg(PANEL)
                    .border_b_1()
                    .border_color(MUTED.opacity(0.14))
                    .flex_row()
                    .gap(px(14.))
                    .items_center()
                    .child(link(
                        "chat-back",
                        || tr("‹ Sessions", "‹ 会话"),
                        move || {
                            dismiss_keyboard();
                            self.request(Command::List {});
                        },
                    ))
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(3.))
                            .child(
                                text(move || {
                                    self.current.get().map(|s| s.title).unwrap_or_default()
                                })
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(16.))
                                .truncate()
                                .text_color(INK),
                            )
                            .child(
                                text(move || {
                                    self.current
                                        .get()
                                        .map(|s| {
                                            format!("{} · {}", s.agent, status_label(s.status))
                                        })
                                        .unwrap_or_default()
                                })
                                .test_id("chat-status")
                                .text_size(px(13.))
                                .text_color(move || {
                                    self.current.get().map(|s| tint(s.status)).unwrap_or(MUTED)
                                }),
                            ),
                    )
                    .child(when(
                        move || {
                            self.capabilities.with(|c| c.stop)
                                && self.current.with(|s| {
                                    s.as_ref().is_some_and(|s| {
                                        matches!(s.status, Status::Running | Status::Approval)
                                    })
                                })
                        },
                        move || {
                            link("chat-stop", || tr("Stop", "停止"), move || self.stop())
                        },
                    )),
            )
            .child(when(
                move || self.truncated.get(),
                move || {
                    view().px(px(16.)).pt(px(8.)).child(label(|| {
                        tr("Some message text was clipped.", "部分消息内容已截断。")
                    }))
                },
            ))
            .child(when(
                move || self.has_more.get() && !self.pending.get(),
                move || {
                    view().w_full().px(px(16.)).pt(px(8.)).child(link(
                        "chat-history",
                        || tr("Load earlier messages", "加载更早消息"),
                        move || self.load_older(),
                    ))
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
                        message_row(row)
                    },
                )
                .estimated_item_size(px(92.))
                .follow_end(px(96.))
                .flex_1()
                .w_full()
                .empty(view().px(px(18.)).py(px(30.)).child(label(|| {
                    tr(
                        "Send a message to start this session.",
                        "发送消息，开始这次会话。",
                    )
                }))),
            )
            .child(self.approval_panel())
            .child(
                view()
                    .w_full()
                    .px(px(14.))
                    .pt(px(8.))
                    .gap(px(6.))
                    .child(self.error_view())
                    .child(when(
                        move || !writable(),
                        move || label(|| request_error(Problem::ReadOnly)),
                    ))
                    .child(when(writable, move || {
                        view()
                            .flex_row()
                            .items_center()
                            .bg(PANEL)
                            .rounded(px(18.))
                            .p(px(7.))
                            .gap(px(8.))
                            .child(
                                input()
                                    .test_id("chat-input")
                                    .label(move || tr("Message", "消息"))
                                    .placeholder(move || {
                                        tr("Message the agent…", "给智能体发消息…")
                                    })
                                    .value(move || self.draft.get())
                                    .on_change(move |s: &str| self.draft.set(s.into()))
                                    .readonly(move || self.pending.get())
                                    .multiline(true)
                                    .flex_1()
                                    .min_w(px(0.))
                                    .h(px(56.))
                                    .px(px(8.))
                                    .text_color(INK)
                                    .text_size(px(16.)),
                            )
                            .child(
                                button()
                                    .test_id("chat-send")
                                    .h(px(44.))
                                    .px(px(16.))
                                    .rounded(px(14.))
                                    .items_center()
                                    .justify_center()
                                    .disabled(move || {
                                        !available() || self.draft.with(|s| s.trim().is_empty())
                                    })
                                    .bg(move || {
                                        if available() && self.draft.with(|s| !s.trim().is_empty())
                                        {
                                            BLUE_BUTTON
                                        } else {
                                            MUTED.opacity(0.22)
                                        }
                                    })
                                    .on_press(move || self.send())
                                    .child(
                                        text(move || tr("Send", "发送"))
                                            .text_color(move || {
                                                if available()
                                                    && self.draft.with(|s| !s.trim().is_empty())
                                                {
                                                    WHITE
                                                } else {
                                                    MUTED
                                                }
                                            })
                                            .font_weight(FontWeight::SEMIBOLD),
                                    ),
                            )
                    })),
            )
    }
}

const BLUE_BUTTON: AdaptiveColor = AdaptiveColor::rgb(0x3455d9, 0x435fd5);
const AMBER: AdaptiveColor = AdaptiveColor::rgb(0x9a5b00, 0xf2c14e);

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

fn message_row(row: Memo<Option<Message>>) -> impl IntoElement {
    let kind = computed(move || row.with(|item| item.as_ref().map(MessageKind::of)));
    view()
        .w_full()
        .px(px(16.))
        .py(px(10.))
        .child(dynamic(move || match kind.get() {
            Some(MessageKind::User) => view()
                .w_full()
                .gap(px(6.))
                .pl(px(24.))
                .child(
                    text(|| tr("You", "你"))
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(BLUE),
                )
                .child(
                    text(move || match row.get() {
                        Some(Message::User { text, .. }) => text,
                        _ => String::new(),
                    })
                    .selectable(true)
                    .text_size(px(16.))
                    .line_height(px(24.))
                    .text_color(INK)
                    .p(px(12.))
                    .rounded(px(14.))
                    .bg(BLUE.opacity(0.09)),
                )
                .into_element(),
            Some(MessageKind::Assistant) => view()
                .w_full()
                .gap(px(6.))
                .child(
                    text(|| tr("Assistant", "助手"))
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(MUTED),
                )
                .child(
                    nsh_base::text_view()
                        .w_full()
                        .markdown(move || match row.get() {
                            Some(Message::Assistant { text, .. }) => Some(SharedString::from(text)),
                            _ => None,
                        })
                        .options(markdown_options())
                        .selectable(true)
                        .text_color(INK)
                        .code_block_actions(vec![TextViewCodeAction::new("copy")]),
                )
                .into_element(),
            Some(MessageKind::Thinking) => view()
                .w_full()
                .gap(px(5.))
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
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(MUTED),
                )
                .child(
                    view()
                        .w_full()
                        .rounded(px(12.))
                        .bg(MUTED.opacity(0.10))
                        .px(px(12.))
                        .py(px(9.))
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
                .into_element(),
            Some(MessageKind::Tool) => view()
                .w_full()
                .rounded(px(12.))
                .bg(PANEL)
                .border_1()
                .border_color(MUTED.opacity(0.16))
                .p(px(10.))
                .gap(px(5.))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(10.))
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
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(13.))
                            .text_color(INK),
                        )
                        .child(
                            text(move || match row.get() {
                                Some(Message::Tool { status, .. }) => tool_status_label(status),
                                _ => "",
                            })
                            .text_size(px(12.))
                            .text_color(move || match row.get() {
                                Some(Message::Tool { status, .. }) => tool_status_color(status),
                                _ => MUTED,
                            }),
                        ),
                )
                .child(when(
                    move || match row.get() {
                        Some(Message::Tool {
                            output: Some(output),
                            ..
                        }) => !output.trim().is_empty(),
                        _ => false,
                    },
                    move || {
                        view().pt(px(4.)).child(
                            text(move || match row.get() {
                                Some(Message::Tool { output, .. }) => output.unwrap_or_default(),
                                _ => String::new(),
                            })
                            .selectable(true)
                            .font_family("monospace")
                            .text_size(px(12.))
                            .line_height(px(18.))
                            .text_color(MUTED),
                        )
                    },
                ))
                .into_element(),
            Some(MessageKind::Notice) => view()
                .w_full()
                .child(
                    text(move || match row.get() {
                        Some(Message::Notice { text, .. }) => text,
                        _ => String::new(),
                    })
                    .selectable(true)
                    .text_size(px(14.))
                    .line_height(px(21.))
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
