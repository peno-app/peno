use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RetryWake {
    Stop,
    Wake,
    Now,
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

const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

fn link_failure_end(err: Failure) -> ServeEnd {
    ServeEnd::Failed(err)
}

#[derive(Debug, PartialEq)]
enum RequestEvent {
    Apply {
        update: Box<Update>,
        complete: bool,
        sent: bool,
    },
    Buffered,
    Ignore,
    Resync,
}

/// Tracks the single in-flight command slot and directory reassembly without
/// coupling stale/late protocol traffic to transport lifetime.
#[derive(Default)]
struct LinkRequests {
    last_id: u64,
    current: Option<(u64, bool)>,
    directory: probe::app::DirectoryReceiver,
}

impl LinkRequests {
    fn begin(&mut self, sent: bool) -> u64 {
        self.last_id += 1;
        self.current = Some((self.last_id, sent));
        self.directory = probe::app::DirectoryReceiver::default();
        self.last_id
    }

    fn in_flight(&self) -> bool {
        self.current.is_some()
    }

    fn on_timeout(&mut self) -> bool {
        let had_request = self.current.take().is_some();
        if had_request {
            self.directory = probe::app::DirectoryReceiver::default();
        }
        had_request
    }

    fn on_update(&mut self, update: Update) -> RequestEvent {
        let reply = update.reply;
        if reply != 0 && self.current.map(|(id, _)| id) != Some(reply) {
            return RequestEvent::Ignore;
        }
        let matches_current = reply != 0 && self.current.map(|(id, _)| id) == Some(reply);
        match self.directory.push(update) {
            Ok(Some(update)) => {
                let (complete, sent) = if matches_current {
                    let (_, is_send) = self.current.take().expect("matches_current checked");
                    (true, is_send && !matches!(update.view, View::Error { .. }))
                } else {
                    (false, false)
                };
                RequestEvent::Apply {
                    update: Box::new(update),
                    complete,
                    sent,
                }
            }
            Ok(None) => RequestEvent::Buffered,
            Err(_) => {
                self.current = None;
                RequestEvent::Resync
            }
        }
    }
}

impl Chat {
    pub(super) fn observe_lifecycle(self) {
        use nsh_core::platform::{Lifecycle, NetworkKind};
        let background = stored(false);
        let last_network = stored(None::<NetworkKind>);
        effect(move || {
            let network = network();
            let kind = network.kind;
            let changed = last_network.with(|previous| {
                let changed = previous.is_some_and(|old| old != kind);
                *previous = Some(kind);
                changed
            });
            match lifecycle() {
                Lifecycle::Background => {
                    background.replace(true);
                    self.flush_offline_cache_writes();
                }
                Lifecycle::Active if background.replace(false) => {
                    self.check_permission(false);
                    self.sync_now();
                }
                _ => {}
            }
            if changed && network.online() && self.phase.get_untracked() == Phase::Reconnecting {
                self.retry_wake.with(|wake| wake.notify_one());
            }
        });
    }

    fn sync_now(self) {
        if self.saved.with(|s| s.is_none()) {
            crate::push::finish_wake(nsh_extra::push::BackgroundResult::NoData);
        } else if self.phase.get_untracked() == Phase::Online {
            self.refresh.replace(true);
            self.flush_navigation();
        } else {
            self.wake.with(|wake| wake.notify_one());
        }
    }

    pub(super) fn flush_navigation(self) {
        if self.pending.get_untracked() || self.phase.get_untracked() != Phase::Online {
            return;
        }
        let pending = self.pending_open.replace(None);
        if !self.refresh.replace(false) && pending.is_none() {
            self.flush_workspace_icons();
            return;
        }
        if pending.is_some() {
            self.routes
                .update(|r| r.retain(|v| !matches!(v, Route::Devices)));
        }
        // Cross-workspace opens go through `Workspaces` (which clears the host's
        // open session) and `SelectWorkspace` before `Open`; the daemon rejects
        // `SelectWorkspace` while any conversation is open on that link.
        match pending {
            Some((workspace, session)) => {
                if workspace != 0 && workspace != self.active_workspace.get_untracked() {
                    self.workspace_target.replace(Some((workspace, session)));
                    self.request(Command::Workspaces {});
                } else {
                    self.request(Command::Open { session });
                }
            }
            None => {
                let route_session = self.routes.with_untracked(|routes| {
                    routes.iter().find_map(|r| match r {
                        Route::Conversation(id) => Some(*id),
                        _ => None,
                    })
                });
                self.request(match route_session {
                    Some(session) => Command::Open { session },
                    None => Command::Workspaces {},
                });
            }
        }
        if !self.pending.get_untracked() {
            self.flush_workspace_icons();
        }
    }

    pub(super) fn start_push(self) {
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
                        .rsplit(':')
                        .next()
                        .and_then(|s| s.parse::<u64>().ok())
                        .filter(|&session| id.as_str() == self.notice_id(session))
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
            crate::push::Signal::Wake => self.sync_now(),
        }
    }

    fn open_from_notice(self, session: u64) {
        if self.saved.with(|saved| saved.is_some()) {
            let placeholder = Session {
                id: session,
                title: String::new(),
                agent: String::new(),
                agent_id: None,
                status: Status::Loading,
                writable: true,
                pinned: false,
                draft: false,
                updated_at_ms: None,
                last_message: None,
            };
            self.open_conversation(0, placeholder);
        }
    }

    pub(super) fn check_permission(self, ask: bool) {
        self.owner.run(|| {
            spawn(async move {
                let mut permission = notification_permission().await;
                if ask && permission == NotificationPermission::Default {
                    permission = request_notification_permission().await;
                }
                if self.permission.get_untracked() != permission {
                    self.close_approval_notice();
                }
                self.permission.set(permission);
                self.settings_available.set(app_settings_available().await);
            })
        });
    }

    pub(super) fn show_approval_notice(self, session: u64, title: &str, body: &str) {
        if self.notice.with(|notice| *notice == Some(session)) {
            return;
        }
        self.close_approval_notice();
        self.notice.replace(Some(session));
        let id = self.notice_id(session);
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
                if self.notice_id(session) != id || self.notice.with(|n| *n != Some(session)) {
                    return;
                }
                self.permission.set(permission);
                if permission == NotificationPermission::Granted {
                    let _ = show_notification(Notification::new(id.clone(), title, body)).await;
                    if self.notice_id(session) == id && self.notice.with(|n| *n == Some(session)) {
                        set_badge(1);
                    } else {
                        close_notification(id);
                    }
                }
            })
        });
    }

    pub(super) fn close_approval_notice(self) {
        if let Some(session) = self.notice.replace(None) {
            close_notification(self.notice_id(session));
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

    pub(super) fn clear_diag(self) {
        self.diag.set(Vec::new());
        self.diag_open.set(false);
        self.diag_copied.set(false);
        Storage::remove_item(DIAG_KEY);
    }

    pub(super) fn copy_diag(self) {
        let relay = self
            .saved
            .with(|s| s.as_ref().map(|c| c.url.clone()))
            .unwrap_or_default();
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
        drop(set_clipboard_text(text));
        self.diag_copied.set(true);
    }

    pub(super) fn retry_now(self) {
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

    pub(super) fn resume(self) {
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
        self.check_permission(false);
        self.owner.run(|| {
            spawn(async move {
                let mut stop = rx;
                self.drive(None, credentials, &mut stop).await;
            });
        });
    }

    pub(super) fn connect(self) {
        if self.devices.with_untracked(|d| d.locked) {
            self.error.set(crate::i18n::pairings_locked().into());
            return;
        }
        if self.phase.get_untracked() != Phase::Offline {
            return;
        }
        dismiss_keyboard();
        let ticket = self.invitation.get_untracked();
        let invite = match probe::Invite::parse(&ticket) {
            Ok(invite) => invite,
            Err(_) => {
                self.error
                    .set(crate::i18n::invitation_error(&ticket).into());
                return;
            }
        };
        let relay = invite.relay.clone().unwrap_or_default();
        let direct_only = invite.relay.is_none();
        let Some(identity) = self.devices.with_untracked(|d| d.phone_identity()) else {
            self.error.set(crate::i18n::pairings_locked().into());
            return;
        };
        let token = self.devices.with_untracked(|d| d.relay_token(&relay));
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
                    result = probe::phone_pair(&ticket, &identity, token.as_deref(), |code, tx| {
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
                        self.remember(credentials.clone());
                        self.approval.replace(None);
                        self.phase.set(Phase::Online);
                        self.check_permission(false);
                        self.drive(Some(link), credentials, &mut stop).await;
                    }
                    Err(err) => {
                        self.approval.replace(None);
                        self.cancel.replace(None);
                        self.phase.set(Phase::Offline);
                        self.error.set(
                            if direct_only {
                                crate::i18n::direct_link_error(err)
                            } else {
                                link_error(err)
                            }
                            .to_owned(),
                        );
                    }
                }
            });
        });
    }

    pub(super) fn disconnect(self) {
        if let Some(tx) = self.cancel.replace(None) {
            let _ = tx.send(());
        }
        self.approval_code.set(String::new());
    }

    async fn finish_stopped(self, credentials: Option<&Credentials>) {
        if self.complete_switch() {
            return;
        }
        self.approval.replace(None);
        self.cancel.replace(None);
        self.commands.replace(None);
        self.saved.replace(None);
        self.forget_active();
        self.reconnect.set(None);
        self.transport.set(None);
        self.latency.set(None);
        self.clear_diag();
        self.reset_view();
        self.pending.set(false);
        self.error.set(String::new());
        self.phase.set(Phase::Offline);
        if let Some(credentials) = credentials {
            let _ = tokio::time::timeout(
                Duration::from_secs(2),
                probe::unpair(credentials, probe::link::Role::Mobile),
            )
            .await;
        }
    }

    fn expire(self, err: Failure) {
        self.approval.replace(None);
        self.cancel.replace(None);
        self.commands.replace(None);
        self.saved.replace(None);
        self.forget_active();
        self.reconnect.set(None);
        self.transport.set(None);
        self.latency.set(None);
        self.clear_diag();
        self.reset_view();
        self.pending.set(false);
        self.phase.set(Phase::Offline);
        self.error.set(resume_error(err).to_owned());
    }

    pub(super) async fn drive(
        self,
        initial: Option<probe::Phone>,
        mut credentials: Credentials,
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
                        result = probe::phone_resume_with_hint(
                            &credentials,
                            network().kind
                                != nsh_core::platform::NetworkKind::Cellular,
                        ) => result,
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
                            self.latency.set(None);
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
            self.note_link(&mut credentials, &link);
            let end = self.serve_link(&mut link, &mut credentials, stop).await;
            self.sending.set(false);
            self.upload.set(None);
            self.push_tx.replace(None);
            self.device_name_tx.replace(None);
            self.relay_push.set(None);
            self.registered.set(false);
            self.transport.set(None);
            self.latency.set(None);
            if self.complete_switch() {
                return;
            }
            match end {
                ServeEnd::Stopped => {
                    let _ = tokio::time::timeout(
                        Duration::from_secs(1),
                        link.send_aux(&probe::app::PhoneFrame::Unpair {}),
                    )
                    .await;
                    let _ = tokio::time::timeout(Duration::from_secs(1), link.unpair()).await;
                    self.finish_stopped(Some(&credentials)).await;
                    return;
                }
                ServeEnd::Failed(err) if is_permanent(err) => {
                    let _ = tokio::time::timeout(Duration::from_secs(1), link.unpair()).await;
                    self.expire(err);
                    return;
                }
                ServeEnd::Failed(err) => {
                    attempt += 1;
                    let retry_ms = retry.as_millis() as u64;
                    self.phase.set(Phase::Reconnecting);
                    self.latency.set(None);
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

    async fn send_attachments(
        self,
        link: &mut probe::Phone,
        attachments: &[DraftAttachment],
    ) -> Result<(), Failure> {
        use base64::Engine;
        if attachments
            .iter()
            .any(|attachment| attachment.size() == 0 || attachment.size() > MAX_ATTACHMENT_BYTES)
        {
            return Err(Failure::Protocol);
        }
        let total: usize = attachments.iter().map(DraftAttachment::size).sum();
        let mut sent = 0;
        self.upload.set(Some(0));
        for attachment in attachments {
            let chunks = attachment.size().div_ceil(ATTACHMENT_CHUNK_BYTES);
            if chunks == 0 || chunks > u32::MAX as usize {
                return Err(Failure::Protocol);
            }
            link.send_aux(&probe::app::PhoneFrame::AttachmentStart {
                meta: attachment.meta.clone(),
                total: chunks as u32,
            })
            .await?;
            for (index, bytes) in attachment.data.chunks(ATTACHMENT_CHUNK_BYTES).enumerate() {
                link.send_aux(&probe::app::PhoneFrame::AttachmentChunk {
                    id: attachment.meta.id,
                    index: index as u32,
                    total: chunks as u32,
                    data: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes),
                })
                .await?;
                sent += bytes.len();
                self.upload.set(Some(sent * 100 / total));
            }
        }
        Ok(())
    }

    fn note_link(self, credentials: &mut Credentials, link: &probe::Phone) {
        let transport = link.transport();
        self.transport.set(Some(transport));
        let Some(url) = link.direct_url().map(str::to_owned) else {
            self.log_event(DiagEvent::ConnectedRelay);
            return;
        };
        self.log_event(DiagEvent::ConnectedDirect);
        if credentials.last_direct.as_deref() != Some(url.as_str()) {
            credentials.last_direct = Some(url);
            self.saved.replace(Some(credentials.clone()));
            self.devices
                .update(|devices| devices.replace_credentials(credentials));
            self.persist_devices();
        }
    }

    async fn serve_link(
        self,
        link: &mut probe::Phone,
        credentials: &mut Credentials,
        stop: &mut oneshot::Receiver<()>,
    ) -> ServeEnd {
        let (name_tx, mut name_rx) = mpsc::unbounded_channel::<Option<String>>();
        self.device_name_tx.replace(Some(name_tx));
        self.latency.set(None);
        let (tx, mut rx) = mpsc::channel(1);
        self.commands.replace(Some(tx));
        // A restarted daemon can reuse numeric workspace and session IDs.
        self.reset_index();
        self.skills.set(Default::default());
        self.pending.set(false);
        self.relay_push.set(Some(link.push_supported()));
        let identity = crate::device_name::system_identity().clone();
        if let Err(err) = link
            .send_aux(&probe::app::PhoneFrame::DeviceInfo {
                name: identity.name.clone(),
                model: identity.model.clone(),
                os: identity.os.clone(),
                os_version: identity.os_version.clone(),
            })
            .await
        {
            self.commands.replace(None);
            self.pending.set(false);
            return ServeEnd::Failed(err);
        }
        self.refresh.replace(true);
        self.flush_navigation();
        let (push_tx, mut push_rx) = mpsc::unbounded_channel::<String>();
        self.push_tx.replace(Some(push_tx));
        let mut registered_token = String::new();
        let initial_token = self.push_token.get_untracked();
        if link.push_supported() && !initial_token.is_empty() {
            match link.register_push(&initial_token).await {
                Ok(()) => {
                    registered_token = initial_token;
                    self.registered.set(true);
                }
                Err(Failure::Rejected | Failure::RateLimited) => {}
                Err(err) => return ServeEnd::Failed(err),
            }
        }
        let mut requests = LinkRequests::default();
        let mut device_name_synced = false;
        let mut host_device_name = false;
        let mut deadline = tokio::time::Instant::now() + REQUEST_TIMEOUT;
        let mut probe = latency::Probe::new(tokio::time::Instant::now());
        let has_direct = credentials.last_direct.is_some() || !credentials.direct.is_empty();
        let mut next_direct_probe =
            if link.transport() == probe::link::Transport::Relay && has_direct {
                tokio::time::Instant::now() + Duration::from_millis(1500)
            } else {
                tokio::time::Instant::now() + Duration::from_secs(3600)
            };
        let mut network_kind = network().kind;
        loop {
            let wake = probe.next_wake(tokio::time::Instant::now());
            tokio::select! {
                biased;
                _ = &mut *stop => {
                    self.commands.replace(None);
                    self.pending.set(false);
                    return ServeEnd::Stopped;
                }
                Some(token) = push_rx.recv() => {
                    if link.push_supported() && !token.is_empty() && token != registered_token {
                        self.registered.set(false);
                        match link.register_push(&token).await {
                            Ok(()) => { registered_token = token; self.registered.set(true); },
                            Err(Failure::Rejected | Failure::RateLimited) => {}
                            Err(err) => return link_failure_end(err),
                        }
                    }
                }
                Some(command) = rx.recv(), if !requests.in_flight() => {
                    let sent = matches!(command, Command::Send { .. } | Command::SendAttachments { .. });
                    if let Command::SendAttachments { attachments, .. } = &command {
                        let files = self.attachments.get_untracked();
                        let valid = attachments.len() == files.len()
                            && attachments.len() <= MAX_ATTACHMENTS
                            && attachments.iter().eq(files.iter().map(|f| &f.meta));
                        if !valid {
                            self.sending.set(false);
                            self.error.set(request_error(Problem::InvalidPrompt).to_owned());
                            self.pending.set(false);
                            continue;
                        }
                        if let Err(err) = self.send_attachments(link, &files).await {
                            self.commands.replace(None);
                            self.pending.set(false);
                            return link_failure_end(err);
                        }
                    }
                    if let Command::SetWorkspaceIconImage { attachment, .. } = &command {
                        let file = self.workspace_icon_upload.replace(None);
                        let Some(file) = file.filter(|file| file.meta == *attachment) else {
                            self.error.set(request_error(Problem::InvalidPrompt).to_owned());
                            self.pending.set(false);
                            continue;
                        };
                        if let Err(err) = self.send_attachments(link, std::slice::from_ref(&file)).await {
                            self.commands.replace(None);
                            self.pending.set(false);
                            return link_failure_end(err);
                        }
                    }
                    let id = requests.begin(sent);
                    if let Err(err) = link.send(&Query { id, command }).await {
                        self.commands.replace(None);
                        self.pending.set(false);
                        return link_failure_end(err);
                    }
                    deadline = tokio::time::Instant::now() + REQUEST_TIMEOUT;
                }
                Some(name) = name_rx.recv() => {
                    if device_name_synced {
                        let result = if host_device_name {
                            link.send_aux(&probe::app::PhoneFrame::SetDeviceName { name }).await
                        } else {
                            let name = name.unwrap_or_else(|| identity.name.clone());
                            link.send_aux(&probe::app::PhoneFrame::DeviceInfo {
                                name,
                                model: identity.model.clone(),
                                os: identity.os.clone(),
                                os_version: identity.os_version.clone(),
                            }).await
                        };
                        if let Err(err) = result {
                            self.commands.replace(None);
                            self.pending.set(false);
                            return link_failure_end(err);
                        }
                    }
                }
                result = link.recv_event() => {
                    let update = match result {
                        Ok(probe::app::HostOut::Update(update)) => *update,
                        Ok(probe::app::HostOut::Event(probe::app::HostEvent::Pong { id })) => {
                            if let Some(median) = probe.on_pong(id, tokio::time::Instant::now()) {
                                self.latency.set(Some(median));
                                if let Err(err) = link
                                    .send_aux(&probe::app::PhoneFrame::LatencyReport { rtt_ms: median })
                                    .await
                                {
                                    self.commands.replace(None);
                                    self.pending.set(false);
                                    return link_failure_end(err);
                                }
                            }
                            continue;
                        }
                        Ok(probe::app::HostOut::Event(probe::app::HostEvent::HostName { name })) => {
                            let mut changed = false;
                            self.devices.update(|devices| {
                                changed = devices.set_active_host_name(&name);
                            });
                            if changed {
                                self.persist_devices();
                            }
                            continue;
                        }
                        Err(err) => {
                            self.commands.replace(None);
                            self.pending.set(false);
                            return link_failure_end(err);
                        }
                    };
                    match requests.on_update(update) {
                        RequestEvent::Ignore => continue,
                        RequestEvent::Buffered => {
                            // A large reply still owns the request slot until the last frame.
                            if requests.in_flight() {
                                deadline = tokio::time::Instant::now() + REQUEST_TIMEOUT;
                            }
                            continue;
                        }
                        RequestEvent::Resync => {
                            // Stale or malformed partial chunk: drop only the pending operation
                            // and re-request the visible snapshot over the healthy link.
                            batch(|| {
                                self.upload.set(None);
                                self.sending.set(false);
                                self.pending_usage.set(Vec::new());
                                self.pending.set(false);
                            });
                            self.refresh.replace(true);
                            self.flush_navigation();
                            continue;
                        }
                        RequestEvent::Apply { update, complete, sent } => {
                            let Update { reply, view } = *update;
                            let has_capabilities = matches!(
                                &view,
                                View::Workspaces { .. }
                                    | View::Sessions { .. }
                                    | View::Conversation { .. }
                                    | View::Usage { .. }
                            );
                            let mut applied = false;
                            // Publish the free command slot together with its reply. Otherwise a
                            // waiting picker can request the same page before its items arrive.
                            if complete {
                                batch(|| {
                                    self.upload.set(None);
                                    self.sending.set(false);
                                    self.pending.set(false);
                                    self.apply(view, sent);
                                    self.flush_navigation();
                                });
                                applied = true;
                            } else if reply == 0
                                && (!self.pending.get_untracked() || matches!(view, View::Usage { .. }))
                            {
                                // Usage is independent and pushed only on change. Apply it without
                                // releasing a different request's slot or completing its wake.
                                batch(|| {
                                    self.apply(view, false);
                                    self.flush_navigation();
                                });
                                applied = true;
                            }
                            if self.capabilities.with_untracked(|caps| caps.latency) {
                                probe.enable(tokio::time::Instant::now());
                            }
                            if applied && has_capabilities && !device_name_synced {
                                host_device_name = self.capabilities.with_untracked(|caps| caps.device_name);
                                let custom = self.device_name.with_untracked(|name| {
                                    crate::device_name::sanitize_device_name(name)
                                });
                                let result = if host_device_name {
                                    link.send_aux(&probe::app::PhoneFrame::SetDeviceName { name: custom }).await
                                } else if let Some(name) = custom {
                                    link.send_aux(&probe::app::PhoneFrame::DeviceInfo {
                                        name,
                                        model: identity.model.clone(),
                                        os: identity.os.clone(),
                                        os_version: identity.os_version.clone(),
                                    }).await
                                } else {
                                    Ok(())
                                };
                                if let Err(err) = result {
                                    self.commands.replace(None);
                                    self.pending.set(false);
                                    return link_failure_end(err);
                                }
                                device_name_synced = true;
                            }
                        }
                    }
                }
                _ = tokio::time::sleep_until(wake) => {
                    for action in probe.tick(tokio::time::Instant::now()) {
                        match action {
                            latency::ProbeAction::SendPing(id) => {
                                if let Err(err) = link.send_aux(&probe::app::PhoneFrame::Ping { id }).await {
                                    self.commands.replace(None);
                                    self.pending.set(false);
                                    return link_failure_end(err);
                                }
                            }
                            latency::ProbeAction::TimedOut => {
                                return link_failure_end(Failure::Transport);
                            }
                            latency::ProbeAction::Clear => self.latency.set(None),
                        }
                    }
                }
                _ = tokio::time::sleep_until(deadline), if requests.in_flight() => {
                    // Per-request timeout fails only that operation; the transport stays up
                    // and the refresh path re-requests the visible snapshot.
                    requests.on_timeout();
                    batch(|| {
                        self.upload.set(None);
                        self.sending.set(false);
                        self.pending_usage.set(Vec::new());
                        self.pending.set(false);
                    });
                    self.refresh.replace(true);
                    self.flush_navigation();
                }
                _ = tokio::time::sleep(Duration::from_millis(500)) => {
                    let kind = network().kind;
                    if kind != network_kind {
                        network_kind = kind;
                        if kind == nsh_core::platform::NetworkKind::Cellular
                            && link.transport() == probe::link::Transport::Direct
                        {
                            // Leaving Wi-Fi invalidates the LAN socket immediately.
                            return link_failure_end(Failure::Transport);
                        }
                        if kind != nsh_core::platform::NetworkKind::Cellular
                            && link.transport() == probe::link::Transport::Relay
                            && has_direct
                        {
                            next_direct_probe = tokio::time::Instant::now();
                        }
                    }
                }
                _ = tokio::time::sleep_until(next_direct_probe),
                    if link.transport() == probe::link::Transport::Relay
                        && has_direct
                        && !requests.in_flight()
                        && lifecycle()
                            == nsh_core::platform::Lifecycle::Active =>
                {
                    // A live relay session is upgraded to the direct LAN route without dropping
                    // the logical view: the host swaps its link on DirectEvent::Resumed and the
                    // phone re-requests the visible snapshot on the newly authenticated channel.
                    match tokio::time::timeout(
                        Duration::from_millis(800),
                        probe::phone_resume_direct(credentials),
                    )
                    .await
                    {
                        Ok(Ok(direct)) => {
                            *link = direct;
                            self.note_link(credentials, link);
                            requests = LinkRequests::default();
                            self.refresh.replace(true);
                            self.flush_navigation();
                            next_direct_probe =
                                tokio::time::Instant::now() + Duration::from_secs(3600);
                        }
                        _ => {
                            next_direct_probe =
                                tokio::time::Instant::now() + Duration::from_secs(15);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use probe::app::{Capabilities, Problem, Workspace};

    fn caps() -> Capabilities {
        Capabilities {
            stop: true,
            approvals: true,
            allow_always: true,
            queue: true,
            queue_actions: false,
            controls: true,
            manage: true,
            attachments: false,
            skills: false,
            quotas: false,
            latency: false,
            device_name: false,
        }
    }

    fn workspaces_view(reply: u64, active: u64, group_ids: &[u64], more: bool) -> Update {
        Update {
            reply,
            view: View::Workspaces {
                active,
                workspaces: group_ids
                    .iter()
                    .map(|id| Workspace {
                        id: *id,
                        name: format!("ws-{id}"),
                        icon: None,
                        sessions: vec![],
                        truncated: false,
                    })
                    .collect(),
                agent: None,
                agents: vec![],
                capabilities: caps(),
                more,
            },
        }
    }

    #[test]
    fn stray_reply_id_does_not_disconnect_and_matching_reply_still_completes() {
        let mut requests = LinkRequests::default();
        let id = requests.begin(false);
        assert_eq!(id, 1);
        let stray = Update {
            reply: 999,
            view: View::Error {
                reason: Problem::Busy,
            },
        };
        assert_eq!(requests.on_update(stray), RequestEvent::Ignore);
        assert!(requests.in_flight());

        let reply = Update {
            reply: id,
            view: View::Error {
                reason: Problem::Missing,
            },
        };
        assert_eq!(
            requests.on_update(reply.clone()),
            RequestEvent::Apply {
                update: Box::new(reply.clone()),
                complete: true,
                sent: false,
            }
        );
        assert!(!requests.in_flight());
    }

    #[test]
    fn late_reply_after_timeout_is_ignored_and_next_request_is_unaffected() {
        let mut requests = LinkRequests::default();
        let first_id = requests.begin(true);
        assert!(requests.on_timeout());
        assert!(!requests.in_flight());
        assert!(!requests.on_timeout());

        let second_id = requests.begin(false);
        assert_ne!(second_id, first_id);
        let late = Update {
            reply: first_id,
            view: View::Error {
                reason: Problem::Stale,
            },
        };
        assert_eq!(requests.on_update(late), RequestEvent::Ignore);
        assert!(requests.in_flight());

        let current_reply = Update {
            reply: second_id,
            view: View::Error {
                reason: Problem::Busy,
            },
        };
        let RequestEvent::Apply { complete, .. } = requests.on_update(current_reply) else {
            panic!("current reply must apply");
        };
        assert!(complete);
        assert!(!requests.in_flight());
    }

    #[test]
    fn stale_directory_chunk_resyncs_without_killing_transport_and_keeps_no_partial_rows() {
        let mut requests = LinkRequests::default();
        let id = requests.begin(false);
        assert_eq!(
            requests.on_update(workspaces_view(id, 1, &[1, 2], true)),
            RequestEvent::Buffered
        );
        // Same reply/active continuation with empty workspaces is stale.
        assert_eq!(
            requests.on_update(workspaces_view(id, 1, &[], false)),
            RequestEvent::Resync
        );
        assert!(!requests.in_flight());

        // Link is still usable: a subsequent request and snapshot complete normally.
        let next_id = requests.begin(false);
        let RequestEvent::Apply {
            update, complete, ..
        } = requests.on_update(workspaces_view(next_id, 2, &[3], false))
        else {
            panic!("fresh snapshot must apply");
        };
        assert!(complete);
        assert_eq!(*update, workspaces_view(next_id, 2, &[3], false));
    }

    #[test]
    fn interleaved_background_views_pass_through_chunked_directory_without_failing() {
        let mut requests = LinkRequests::default();
        let id = requests.begin(false);
        assert_eq!(
            requests.on_update(workspaces_view(id, 1, &[1], true)),
            RequestEvent::Buffered
        );
        let background = Update {
            reply: 0,
            view: View::Error {
                reason: Problem::Busy,
            },
        };
        assert_eq!(
            requests.on_update(background.clone()),
            RequestEvent::Apply {
                update: Box::new(background.clone()),
                complete: false,
                sent: false,
            }
        );
        assert!(requests.in_flight());
        let RequestEvent::Apply { complete, .. } =
            requests.on_update(workspaces_view(id, 1, &[2], false))
        else {
            panic!("continuation must complete directory");
        };
        assert!(complete);
        assert!(!requests.in_flight());
    }

    #[test]
    fn genuine_socket_read_errors_still_surface_disconnect() {
        assert!(matches!(
            link_failure_end(Failure::Transport),
            ServeEnd::Failed(Failure::Transport)
        ));
        assert!(matches!(
            link_failure_end(Failure::Mismatch),
            ServeEnd::Failed(Failure::Mismatch)
        ));
        assert!(matches!(
            link_failure_end(Failure::PeerOffline),
            ServeEnd::Failed(Failure::PeerOffline)
        ));
    }
}
