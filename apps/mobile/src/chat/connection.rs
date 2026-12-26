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

impl Chat {
    pub(super) fn observe_lifecycle(self) {
        use nsh_core::platform::Lifecycle;
        let background = stored(false);
        effect(move || match lifecycle() {
            Lifecycle::Background => {
                background.replace(true);
            }
            Lifecycle::Active if background.replace(false) => {
                self.check_permission(false);
                self.sync_now();
            }
            _ => {}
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
                        result = probe::phone_resume(&credentials) => result,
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
            self.note_link(&mut credentials, &link);
            let end = self.serve_link(&mut link, stop).await;
            self.sending.set(false);
            self.upload.set(None);
            self.push_tx.replace(None);
            self.relay_push.set(None);
            self.registered.set(false);
            self.transport.set(None);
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
        stop: &mut oneshot::Receiver<()>,
    ) -> ServeEnd {
        let (tx, mut rx) = mpsc::channel(1);
        self.commands.replace(Some(tx));
        // A restarted daemon can reuse numeric workspace and session IDs.
        self.reset_index();
        self.skills.set(Default::default());
        self.pending.set(false);
        self.relay_push.set(Some(link.push_supported()));
        let identity = crate::device_identity();
        if let Err(err) = link
            .send_aux(&probe::app::PhoneFrame::DeviceInfo {
                name: identity.name,
                model: identity.model,
                os: identity.os,
                os_version: identity.os_version,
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
        let mut id = 0;
        let mut pending = None;
        let mut directory = probe::app::DirectoryReceiver::default();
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
                    if link.push_supported() && !token.is_empty() && token != registered_token {
                        self.registered.set(false);
                        match link.register_push(&token).await {
                            Ok(()) => { registered_token = token; self.registered.set(true); },
                            Err(Failure::Rejected | Failure::RateLimited) => {}
                            Err(err) => return ServeEnd::Failed(err),
                        }
                    }
                }
                Some(command) = rx.recv(), if pending.is_none() => {
                    id += 1;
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
                            return ServeEnd::Failed(err);
                        }
                    }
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
                    if update.reply != 0 && (update.reply != id || pending.is_none()) {
                        self.commands.replace(None);
                        self.pending.set(false);
                        return ServeEnd::Failed(Failure::Protocol);
                    }
                    let Update { reply, view } = match directory.push(update) {
                        Ok(Some(update)) => update,
                        Ok(None) => {
                            // A large reply still owns the request slot until the last frame.
                            if pending.is_some() {
                                deadline = tokio::time::Instant::now() + Duration::from_secs(20);
                            }
                            continue;
                        }
                        Err(_) => {
                            self.commands.replace(None);
                            self.pending.set(false);
                            return ServeEnd::Failed(Failure::Protocol);
                        }
                    };
                    // Publish the free command slot together with its reply. Otherwise a
                    // waiting picker can request the same page before its items arrive.
                    if reply != 0 || !self.pending.get_untracked() {
                        batch(|| {
                            let mut sent = false;
                            if reply != 0 {
                                self.upload.set(None);
                                self.sending.set(false);
                                sent = pending.take() == Some(true) && !matches!(view, View::Error { .. });
                                self.pending.set(false);
                            }
                            self.apply(view, sent);
                            self.flush_navigation();
                        });
                    }
                }
                _ = tokio::time::sleep_until(deadline), if pending.is_some() || self.phase.get_untracked() != Phase::Online => {
                    self.commands.replace(None);
                    self.pending.set(false);
                    return ServeEnd::Failed(Failure::Timeout);
                }
            }
        }
    }
}
