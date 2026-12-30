use super::*;

#[allow(clippy::large_enum_variant)]
enum Attempt {
    Resumed(Result<Host, Failure>),
    Direct(Option<DirectEvent>),
    Command(Option<LinkCommand>),
    Link(Box<Host>),
    Revoked(Result<String, broadcast::error::RecvError>),
}

enum LinkEnd {
    Failed(Failure),
    Replaced(Box<Host>),
    Unpaired,
}

enum WaitEnd {
    Retry,
    Forget,
    Detached,
    Direct(Box<Host>),
    Unpaired,
}

enum DirectWait {
    Link(Box<Host>),
    Forget,
    Detached,
}

struct RetryState {
    delay: Duration,
    last_pushed: Option<String>,
}

// Write consecutive parts without interleaving another reply or a live snapshot.
async fn bind_directory(engine: &EngineHandle, link_id: u64) -> Result<View, Failure> {
    engine
        .mobile_subscribe(link_id)
        .await
        .ok_or(Failure::Protocol)
}

async fn send_update(link: &mut Host, update: &Update) -> Result<(), Failure> {
    if !matches!(update.view, View::Workspaces { .. }) {
        return link.send(update).await;
    }
    match update.clone().into_frames() {
        Ok(frames) => {
            for frame in frames {
                link.send(&frame).await?;
            }
            Ok(())
        }
        Err(reason) => {
            link.send(&Update {
                reply: update.reply,
                view: View::Error { reason },
            })
            .await
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn link_task(
    info: LinkRecord,
    initial: Option<Host>,
    mut commands: mpsc::UnboundedReceiver<LinkCommand>,
    events: mpsc::UnboundedSender<TaskEvent>,
    engine: EngineHandle,
    pool: RelayPool,
    bus: DirectBus,
    mut host_name: watch::Receiver<String>,
) {
    let link_id = info.link_id;
    let credentials = info.credentials.clone();
    let mut direct_events = bus.subscribe(&credentials.pairing_id);
    let notify = |event: LinkEvent| {
        let _ = events.send(TaskEvent::Link(event));
    };
    let mut initial = initial;
    let has_relay = !credentials.url.is_empty() && !credentials.token.is_empty();
    let identity = credential_identity(&credentials);
    let mut retry = RetryState {
        delay: Duration::from_millis(500),
        last_pushed: None,
    };
    let mut revoked_rx = pool.subscribe_revocations();
    let mut relay_activity = pool.subscribe_activity();
    loop {
        let mut link = match initial.take() {
            Some(link) => link,
            None => {
                notify(LinkEvent::State {
                    link_id,
                    state: DeviceState::Reconnecting,
                    transport: None,
                });
                let outcome = if has_relay {
                    let resume = async {
                        let connection = pool
                            .connect(&credentials.url, &identity, &credentials.token)
                            .await?;
                        session::host_resume_shared(&connection, &credentials).await
                    };
                    tokio::pin!(resume);
                    tokio::select! {
                        biased;
                        command = commands.recv() => Attempt::Command(command),
                        event = direct_events.recv() => Attempt::Direct(event),
                        revoked = revoked_rx.recv() => Attempt::Revoked(revoked),
                        result = &mut resume => Attempt::Resumed(result),
                    }
                } else {
                    match wait_direct(
                        &mut commands,
                        &mut direct_events,
                        &events,
                        link_id,
                        &credentials.pairing_id,
                        &mut retry,
                    )
                    .await
                    {
                        DirectWait::Link(link) => Attempt::Link(link),
                        DirectWait::Forget => Attempt::Command(Some(LinkCommand::Forget)),
                        DirectWait::Detached => Attempt::Command(None),
                    }
                };
                match outcome {
                    Attempt::Command(Some(LinkCommand::Forget)) => {
                        unpair_via_pool(&pool, &credentials).await;
                        notify(LinkEvent::Removed {
                            link_id,
                            failure: None,
                        });
                        return;
                    }
                    Attempt::Command(None) => return,
                    Attempt::Command(Some(LinkCommand::Retry)) => {
                        let _ = events.send(TaskEvent::Link(LinkEvent::Reset { link_id }));
                        continue;
                    }
                    Attempt::Link(link) => *link,
                    Attempt::Revoked(Ok(pairing_id)) if pairing_id == credentials.pairing_id => {
                        notify(LinkEvent::Removed {
                            link_id,
                            failure: None,
                        });
                        return;
                    }
                    Attempt::Revoked(_) => continue,
                    Attempt::Direct(Some(DirectEvent::Resumed { pairing_id, link }))
                        if pairing_id == credentials.pairing_id =>
                    {
                        *link
                    }
                    Attempt::Direct(Some(DirectEvent::Verify { reply, .. })) => {
                        let _ = reply.send(false);
                        continue;
                    }
                    Attempt::Direct(Some(DirectEvent::Resumed { link, .. })) => {
                        drop(link);
                        continue;
                    }
                    Attempt::Direct(Some(_)) => continue,
                    Attempt::Direct(None) => return,
                    Attempt::Resumed(Ok(link)) => link,
                    Attempt::Resumed(Err(err)) if is_permanent(err) => {
                        notify(LinkEvent::Removed {
                            link_id,
                            failure: Some(err),
                        });
                        return;
                    }
                    Attempt::Resumed(Err(err)) => {
                        match wait_disconnected(
                            &mut commands,
                            &engine,
                            link_id,
                            &credentials,
                            &mut retry,
                            &pool,
                            &mut direct_events,
                            &mut revoked_rx,
                            &events,
                            Some(err.into()),
                        )
                        .await
                        {
                            WaitEnd::Retry => continue,
                            WaitEnd::Forget => {
                                unpair_via_pool(&pool, &credentials).await;
                                return;
                            }
                            WaitEnd::Detached => return,
                            WaitEnd::Direct(link) => {
                                initial = Some(*link);
                                continue;
                            }
                            WaitEnd::Unpaired => {
                                notify(LinkEvent::Removed {
                                    link_id,
                                    failure: None,
                                });
                                return;
                            }
                        }
                    }
                }
            }
        };
        notify(LinkEvent::State {
            link_id,
            state: DeviceState::Online,
            transport: Some(transport_label(link.transport())),
        });
        retry.delay = Duration::from_millis(500);
        let initial_host_name = host_name.borrow_and_update().clone();
        if let Err(err) = link
            .send_event(&peno_protocol::app::HostEvent::HostName {
                name: initial_host_name,
            })
            .await
        {
            notify(LinkEvent::Removed {
                link_id,
                failure: Some(err),
            });
            return;
        }
        // Reattach the index subscription from one coherent logical snapshot.
        let subscription = match bind_directory(&engine, link_id).await {
            Ok(view) => view,
            Err(err) => {
                notify(LinkEvent::Removed {
                    link_id,
                    failure: Some(err),
                });
                return;
            }
        };
        let subscription = Update {
            reply: 0,
            view: subscription,
        };
        if let Err(err) = send_update(&mut link, &subscription).await {
            notify(LinkEvent::Removed {
                link_id,
                failure: Some(err),
            });
            return;
        }
        let mut last_phone_id = 0u64;
        let mut last_view = Some(subscription.view);
        let mut last_usage: Option<View> = None;
        let mut changes = engine.subscribe_changes();
        let mut pending_push = false;
        let mut push_ticker = tokio::time::interval(Duration::from_millis(160));
        push_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut usage_ticker = tokio::time::interval(Duration::from_secs(5));
        usage_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let end = loop {
            tokio::select! {
                biased;
                command = commands.recv() => match command {
                    Some(LinkCommand::Forget) => {
                        let _ = timeout(Duration::from_secs(1), link.unpair()).await;
                        notify(LinkEvent::Removed { link_id, failure: None });
                        return;
                    }
                    Some(LinkCommand::Retry) => {}
                    None => return,
                },
                changed = host_name.changed() => {
                    if changed.is_err() {
                        break LinkEnd::Failed(Failure::Transport);
                    }
                    let name = host_name.borrow_and_update().clone();
                    if let Err(err) = link
                        .send_event(&peno_protocol::app::HostEvent::HostName { name })
                        .await
                    {
                        break LinkEnd::Failed(err);
                    }
                },
                activity = relay_activity.recv() => match activity {
                    Ok(pairing_id)
                        if pairing_id == credentials.pairing_id
                            && link.transport() == Transport::Direct =>
                    {
                        // The phone only starts a relay handshake after its direct path failed.
                        break LinkEnd::Failed(Failure::PeerOffline);
                    }
                    Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => {}
                },
                event = direct_events.recv() => match event {
                    Some(DirectEvent::Verify { reply, .. }) => {
                        let _ = reply.send(false);
                    }
                    Some(DirectEvent::Resumed {
                        pairing_id,
                        link: new_link,
                    }) if pairing_id == credentials.pairing_id => {
                        break LinkEnd::Replaced(new_link);
                    }
                    Some(DirectEvent::Resumed { link: new_link, .. }) => {
                        drop(new_link);
                    }
                    Some(DirectEvent::Disabled) => {
                        if link.transport() == Transport::Direct {
                            break LinkEnd::Failed(Failure::Transport);
                        }
                    }
                    Some(DirectEvent::Paired { .. })
                    | Some(DirectEvent::PairFailed { .. }) => {}
                    None => return,
                },
                revoked = revoked_rx.recv() => match revoked {
                    Ok(pairing_id) if pairing_id == credentials.pairing_id => {
                        break LinkEnd::Unpaired;
                    }
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => return,
                },
                result = link.recv() => {
                    let frame = match result {
                        Ok(frame) => frame,
                        Err(err) => break LinkEnd::Failed(err),
                    };
                    match frame {
                        peno_protocol::app::HostFrame::Phone(PhoneFrame::DeviceInfo {
                            name,
                            model,
                            os,
                            os_version,
                        }) => {
                            notify(LinkEvent::DeviceIdentity {
                                link_id,
                                name,
                                model,
                                os,
                                os_version,
                            });
                        }
                        peno_protocol::app::HostFrame::Phone(PhoneFrame::SetDeviceName {
                            name,
                        }) => {
                            notify(LinkEvent::DeviceName { link_id, name });
                        }
                        peno_protocol::app::HostFrame::Phone(PhoneFrame::Unpair {}) => {
                            break LinkEnd::Unpaired;
                        }
                        peno_protocol::app::HostFrame::Phone(PhoneFrame::AttachmentStart { meta, total }) => {
                            let frame = PhoneFrame::AttachmentStart { meta, total };
                            let _ = engine.mobile_frame(link_id, frame).await;
                        }
                        peno_protocol::app::HostFrame::Phone(PhoneFrame::AttachmentChunk { id, index, total, data }) => {
                            let frame = PhoneFrame::AttachmentChunk { id, index, total, data };
                            let _ = engine.mobile_frame(link_id, frame).await;
                        }
                        peno_protocol::app::HostFrame::Phone(PhoneFrame::Ping { id }) => {
                            if id == 0 {
                                break LinkEnd::Failed(Failure::Protocol);
                            }
                            let pong = peno_protocol::app::HostEvent::Pong { id };
                            if let Err(err) = link.send_event(&pong).await {
                                break LinkEnd::Failed(err);
                            }
                        }
                        peno_protocol::app::HostFrame::Phone(PhoneFrame::LatencyReport { rtt_ms }) => {
                            if rtt_ms <= peno_protocol::app::MAX_LATENCY_MS {
                                notify(LinkEvent::Latency { link_id, rtt_ms });
                            }
                        }
                        peno_protocol::app::HostFrame::Phone(PhoneFrame::PairingStatus { .. }) => {}
                        peno_protocol::app::HostFrame::Query(query) => {
                            if query.id <= last_phone_id {
                                break LinkEnd::Failed(Failure::Protocol);
                            }
                            last_phone_id = query.id;
                            let Some(reply) = engine.mobile_command(link_id, query.command).await else { break LinkEnd::Failed(Failure::Transport) };
                            let update = Update { reply: query.id, view: reply.view };
                            if let Err(err) = send_update(&mut link, &update).await {
                                break LinkEnd::Failed(err);
                            }
                            if matches!(update.view, View::Usage { .. }) {
                                // Compare the next push with what the phone actually saw, even
                                // if a fast retry ends with exactly the same error as before.
                                last_usage = Some(update.view);
                            } else if matches!(update.view, View::Workspaces { .. } | View::Sessions { .. } | View::Conversation { .. }) {
                                last_view = Some(update.view);
                            }
                        }
                    }
                },
                changed = changes.changed() => {
                    if changed.is_err() { return; }
                    // Coalesce bursts into at most one push per 160ms frame.
                    pending_push = true;
                },
                _ = push_ticker.tick(), if pending_push => {
                    pending_push = false;
                    let view = engine.mobile_snapshot(link_id).await;
                    if let Some(view) = view
                        && last_view.as_ref() != Some(&view)
                    {
                        let update = Update { reply: 0, view };
                        if let Err(err) = send_update(&mut link, &update).await {
                            break LinkEnd::Failed(err);
                        }
                        last_view = Some(update.view);
                    }
                    if let Ok(usage) = engine.mobile_usage_view().await
                        && last_usage.as_ref() != Some(&usage)
                    {
                        let update = Update { reply: 0, view: usage };
                        if let Err(err) = send_update(&mut link, &update).await {
                            break LinkEnd::Failed(err);
                        }
                        last_usage = Some(update.view);
                    }
                },
                _ = usage_ticker.tick() => {
                    if let Ok(usage) = engine.mobile_usage_view().await
                        && last_usage.as_ref() != Some(&usage)
                    {
                        let update = Update { reply: 0, view: usage };
                        if let Err(err) = send_update(&mut link, &update).await {
                            break LinkEnd::Failed(err);
                        }
                        last_usage = Some(update.view);
                    }
                },
            }
        };
        match end {
            LinkEnd::Replaced(new_link) => {
                initial = Some(*new_link);
            }
            LinkEnd::Unpaired => {
                unpair_via_pool(&pool, &credentials).await;
                engine.clear_mobile(link_id);
                notify(LinkEvent::Removed {
                    link_id,
                    failure: None,
                });
                return;
            }
            LinkEnd::Failed(err) if is_permanent(err) => {
                let _ = timeout(Duration::from_secs(1), link.unpair()).await;
                engine.clear_mobile(link_id);
                notify(LinkEvent::Removed {
                    link_id,
                    failure: Some(err),
                });
                return;
            }
            LinkEnd::Failed(err) => {
                drop(link);
                notify(LinkEvent::State {
                    link_id,
                    state: DeviceState::Reconnecting,
                    transport: None,
                });
                match wait_disconnected(
                    &mut commands,
                    &engine,
                    link_id,
                    &credentials,
                    &mut retry,
                    &pool,
                    &mut direct_events,
                    &mut revoked_rx,
                    &events,
                    Some(err.into()),
                )
                .await
                {
                    WaitEnd::Retry => {}
                    WaitEnd::Forget => {
                        unpair_via_pool(&pool, &credentials).await;
                        return;
                    }
                    WaitEnd::Detached => return,
                    WaitEnd::Direct(new_link) => initial = Some(*new_link),
                    WaitEnd::Unpaired => {
                        notify(LinkEvent::Removed {
                            link_id,
                            failure: None,
                        });
                        return;
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn wait_disconnected(
    commands: &mut mpsc::UnboundedReceiver<LinkCommand>,
    engine: &EngineHandle,
    link_id: u64,
    credentials: &Credentials,
    retry: &mut RetryState,
    pool: &RelayPool,
    direct_events: &mut DirectSubscription,
    revoked_rx: &mut broadcast::Receiver<String>,
    events: &mpsc::UnboundedSender<TaskEvent>,
    failure: Option<FailureKind>,
) -> WaitEnd {
    let has_relay = !credentials.url.is_empty() && !credentials.token.is_empty();
    let deadline = tokio::time::Instant::now() + retry.delay;
    loop {
        if has_relay
            && let Some(view) = engine.mobile_snapshot(link_id).await
            && let Some(key) = approval_key(&view)
            && retry.last_pushed.as_ref() != Some(&key)
        {
            let identity = credential_identity(credentials);
            if let Ok(connection) = pool
                .connect(&credentials.url, &identity, &credentials.token)
                .await
                && let Ok(sent) = timeout(
                    Duration::from_secs(2),
                    session::host_push_shared(&connection, &credentials.pairing_id),
                )
                .await
                .unwrap_or(Ok(false))
            {
                let _ = sent;
            }
            retry.last_pushed = Some(key);
        }
        let now = tokio::time::Instant::now();
        if now >= deadline {
            retry.delay = next_retry(retry.delay);
            let _ = events.send(TaskEvent::Link(LinkEvent::Attempt { link_id, failure }));
            return WaitEnd::Retry;
        }
        let step = (deadline - now).min(Duration::from_millis(250));
        tokio::select! {
            biased;
            command = commands.recv() => match command {
                Some(LinkCommand::Forget) => return WaitEnd::Forget,
                Some(LinkCommand::Retry) => {
                    retry.delay = Duration::from_millis(500);
                    let _ = events.send(TaskEvent::Link(LinkEvent::Reset { link_id }));
                    return WaitEnd::Retry;
                }
                None => return WaitEnd::Detached,
            },
            event = direct_events.recv() => match event {
                Some(DirectEvent::Resumed { pairing_id, link })
                    if pairing_id == credentials.pairing_id =>
                {
                    return WaitEnd::Direct(link);
                }
                Some(DirectEvent::Resumed { link, .. }) => drop(link),
                Some(DirectEvent::Verify { reply, .. }) => {
                    let _ = reply.send(false);
                }
                Some(DirectEvent::Paired { .. })
                | Some(DirectEvent::PairFailed { .. })
                | Some(DirectEvent::Disabled) => {}
                None => return WaitEnd::Detached,
            },
            revoked = revoked_rx.recv() => match revoked {
                Ok(pairing_id) if pairing_id == credentials.pairing_id => {
                    return WaitEnd::Unpaired;
                }
                Ok(_) => {}
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => return WaitEnd::Detached,
            },
            _ = tokio::time::sleep(step) => {}
        }
    }
}

fn next_retry(delay: Duration) -> Duration {
    let base = (delay * 2).min(RETRY_MAX);
    let spread = (base.as_millis() as u64 / 10).max(1);
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.subsec_nanos() as u64)
        .unwrap_or(0);
    let offset = (seed % (spread * 2)) as i64 - spread as i64;
    Duration::from_millis((base.as_millis() as i64 + offset).max(100) as u64)
}

async fn wait_direct(
    commands: &mut mpsc::UnboundedReceiver<LinkCommand>,
    direct_events: &mut DirectSubscription,
    events: &mpsc::UnboundedSender<TaskEvent>,
    link_id: u64,
    expected: &str,
    retry: &mut RetryState,
) -> DirectWait {
    let mut delay = retry.delay.max(Duration::from_millis(500));
    loop {
        tokio::select! {
            biased;
            command = commands.recv() => match command {
                Some(LinkCommand::Forget) => return DirectWait::Forget,
                Some(LinkCommand::Retry) => {
                    let _ = events.send(TaskEvent::Link(LinkEvent::Reset { link_id }));
                    delay = Duration::from_millis(500);
                    retry.delay = delay;
                }
                None => return DirectWait::Detached,
            },
            event = direct_events.recv() => match event {
                Some(DirectEvent::Resumed { pairing_id, link }) if pairing_id == expected => {
                    return DirectWait::Link(link);
                }
                Some(DirectEvent::Resumed { link, .. }) => drop(link),
                Some(DirectEvent::Verify { reply, .. }) => {
                    let _ = reply.send(false);
                }
                Some(DirectEvent::Paired { .. })
                | Some(DirectEvent::PairFailed { .. })
                | Some(DirectEvent::Disabled) => {}
                None => return DirectWait::Detached,
            },
            _ = tokio::time::sleep(delay) => {
                let _ = events.send(TaskEvent::Link(LinkEvent::Attempt {
                    link_id,
                    failure: Some(FailureKind::Transport),
                }));
                delay = next_retry(delay);
                retry.delay = delay;
            },
        }
    }
}
