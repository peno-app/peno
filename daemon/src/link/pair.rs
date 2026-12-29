use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) async fn pair_task(
    dir: PathBuf,
    address: String,
    task_id: u64,
    mut commands: mpsc::UnboundedReceiver<PairCommand>,
    events: mpsc::UnboundedSender<TaskEvent>,
    engine: EngineHandle,
    direct: DirectHub,
    pool: RelayPool,
    bus: DirectBus,
) {
    let emit = |event: PairTaskEvent| {
        let _ = events.send(TaskEvent::Pair { task_id, event });
    };
    let Ok(mut host) = state::load_identity(&dir) else {
        emit(PairTaskEvent::Completed {
            outcome: PairOutcome::Failed(Failure::Transport),
        });
        return;
    };
    let lan_desired = engine
        .latest()
        .await
        .is_some_and(|snapshot| snapshot.lan_access);
    let direct_urls: Vec<String> = direct
        .await_urls(lan_desired, DIRECT_URL_WAIT)
        .await
        .into_iter()
        .take(MAX_DIRECT_ENDPOINTS)
        .collect();
    let relay = if address.trim().is_empty() {
        None
    } else {
        match normalize_relay(&address) {
            Ok(url) => Some(url),
            Err(_) => {
                emit(PairTaskEvent::Completed {
                    outcome: PairOutcome::Failed(Failure::Address),
                });
                return;
            }
        }
    };
    if relay.is_none() && direct_urls.is_empty() {
        emit(PairTaskEvent::Completed {
            outcome: PairOutcome::Failed(Failure::Address),
        });
        return;
    }
    let offer = match Offer::new() {
        Ok(offer) => offer,
        Err(error) => {
            emit(PairTaskEvent::Completed {
                outcome: PairOutcome::Failed(error),
            });
            return;
        }
    };
    let shared_relay = if let Some(relay_url) = relay.as_deref() {
        match obtain_shared_relay(&dir, &mut host, &direct, &pool, relay_url).await {
            Ok(connection) => Some(connection),
            Err(error) => {
                if direct_urls.is_empty() {
                    emit(PairTaskEvent::Completed {
                        outcome: PairOutcome::Failed(error),
                    });
                    return;
                }
                log::warn!(
                    "peno-daemon: relay registration failed, continuing with LAN direct only: {error:?}"
                );
                None
            }
        }
    } else {
        None
    };

    direct.add_pending(offer.clone(), direct_urls.clone());
    let mut direct_events = bus.subscribe(&offer.pairing_id);
    let mut direct_pending = true;
    let confirm: ConfirmSlot = Arc::new(Mutex::new(None));
    let published = Arc::new(AtomicBool::new(false));
    let direct_approved = Arc::new(AtomicBool::new(false));
    let (relay_tx, mut relay_rx) =
        mpsc::unbounded_channel::<Result<(Host, Credentials), Failure>>();
    let mut relay_active = false;
    let mut cancel_tx: Option<oneshot::Sender<()>> = None;
    let mut relay_handle: Option<tokio::task::JoinHandle<()>> = None;
    if let Some(relay_conn) = shared_relay {
        let (cancel_send, cancel_rx) = oneshot::channel();
        cancel_tx = Some(cancel_send);
        let identity = host.identity.clone();
        let offer_clone = offer.clone();
        let direct_clone = direct_urls.clone();
        let published_flag = published.clone();
        let confirm_slot = confirm.clone();
        let publish_events = events.clone();
        let verify_events = events.clone();
        let relay_conn_clone = relay_conn.clone();
        let direct_approved_flag = direct_approved.clone();
        relay_handle = Some(tokio::spawn(async move {
            let outcome = session::host_pair_relay_shared(
                &relay_conn_clone,
                &identity,
                &offer_clone,
                &direct_clone,
                move |ticket| {
                    published_flag.store(true, Ordering::SeqCst);
                    let _ = publish_events.send(TaskEvent::Pair {
                        task_id,
                        event: PairTaskEvent::Invitation { ticket },
                    });
                },
                move |code, tx| {
                    if direct_approved_flag.load(Ordering::SeqCst) {
                        let _ = tx.send(());
                    } else {
                        *confirm_slot
                            .lock()
                            .unwrap_or_else(|error| error.into_inner()) =
                            Some(ConfirmTarget::Relay(tx));
                        let _ = verify_events.send(TaskEvent::Pair {
                            task_id,
                            event: PairTaskEvent::Verify { code },
                        });
                    }
                },
                cancel_rx,
            )
            .await;
            let _ = relay_tx.send(outcome);
        }));
        relay_active = true;
    } else {
        match build_invitation(&host.identity, &offer, None, &direct_urls) {
            Ok(ticket) => {
                published.store(true, Ordering::SeqCst);
                emit(PairTaskEvent::Invitation { ticket });
            }
            Err(error) => {
                direct.remove_pending(&offer.pairing_id);
                emit(PairTaskEvent::Completed {
                    outcome: PairOutcome::Failed(error),
                });
                return;
            }
        }
    }

    const SECONDARY_RELAY_SIGNAL_WAIT: Duration = Duration::from_secs(18);
    let expiry = tokio::time::sleep_until(Instant::now() + remaining_until(offer.expires_at));
    tokio::pin!(expiry);
    let (direct_done_tx, mut direct_done_rx) =
        mpsc::unbounded_channel::<(Host, Credentials, bool)>();
    let mut direct_awaiting_signal = false;
    let mut direct_ready: Option<(Host, Credentials)> = None;
    let mut relay_result: Option<Result<(Host, Credentials), Failure>> = None;
    let result: Result<(Host, Credentials), Failure> = loop {
        tokio::select! {
            biased;
            _ = &mut expiry => {
                direct.remove_pending(&offer.pairing_id);
                stop_relay(&mut cancel_tx, &mut relay_handle).await;
                clear_confirm(&confirm, true);
                clear_confirm(&confirm, false);
                emit(PairTaskEvent::Completed {
                    outcome: PairOutcome::Failed(Failure::Timeout),
                });
                return;
            }
            Some((link, credentials, relay_bound)) = direct_done_rx.recv(), if direct_awaiting_signal => {
                direct_awaiting_signal = false;
                if !relay_bound {
                    direct.remove_pending(&offer.pairing_id);
                    stop_relay(&mut cancel_tx, &mut relay_handle).await;
                    clear_confirm(&confirm, false);
                    if let Some(Err(_)) = relay_result.take() {
                        // Relay already failed; nothing else to clean up.
                    }
                    break Ok((link, credentials));
                }
                direct_ready = Some((link, credentials));
                if let Some(result) = relay_result.take() {
                    let (direct_link, mut direct_credentials) = direct_ready.take().expect("direct_ready set");
                    match result {
                        Ok((relay_link, relay_credentials)) => {
                            direct_credentials.url = relay_credentials.url;
                            direct_credentials.token = relay_credentials.token;
                            drop(relay_link);
                        }
                        Err(_) => {}
                    }
                    direct.remove_pending(&offer.pairing_id);
                    clear_confirm(&confirm, true);
                    break Ok((direct_link, direct_credentials));
                }
                // Wait for relay_rx to finish; direct_ready stays for merging there.
            }
            outcome = relay_rx.recv(), if relay_active => {
                relay_active = false;
                if let Some(handle) = relay_handle.take() {
                    let _ = timeout(RELAY_CANCEL_WAIT, handle).await;
                }
                let outcome = outcome.unwrap_or(Err(Failure::Transport));
                if let Some((direct_link, mut direct_credentials)) = direct_ready.take() {
                    if let Ok((relay_link, relay_credentials)) = outcome {
                        direct_credentials.url = relay_credentials.url;
                        direct_credentials.token = relay_credentials.token;
                        drop(relay_link);
                    }
                    direct.remove_pending(&offer.pairing_id);
                    clear_confirm(&confirm, true);
                    break Ok((direct_link, direct_credentials));
                }
                if direct_awaiting_signal {
                    relay_result = Some(outcome);
                    continue;
                }
                match outcome {
                    Ok((link, credentials)) => {
                        direct.remove_pending(&offer.pairing_id);
                        clear_confirm(&confirm, true);
                        break Ok((link, credentials));
                    }
                    Err(error) => {
                        clear_confirm(&confirm, false);
                        if !published.load(Ordering::SeqCst) || !direct_pending {
                            direct.remove_pending(&offer.pairing_id);
                            emit(PairTaskEvent::Completed {
                                outcome: PairOutcome::Failed(error),
                            });
                            return;
                        }
                        continue;
                    }
                }
            }
            event = direct_events.recv() => match event {
                Some(DirectEvent::Verify { pairing_id, code, reply }) => {
                    if pairing_id == offer.pairing_id && direct_pending {
                        *confirm.lock().unwrap_or_else(|error| error.into_inner()) =
                            Some(ConfirmTarget::Direct(reply));
                        emit(PairTaskEvent::Verify { code });
                    } else {
                        let _ = reply.send(false);
                    }
                }
                Some(DirectEvent::Paired { pairing_id, link, credentials }) => {
                    if pairing_id == offer.pairing_id && direct_pending {
                        direct.remove_pending(&offer.pairing_id);
                        direct_pending = false;
                        clear_confirm(&confirm, true);
                        if relay_handle.is_some() && relay_active {
                            let mut link = *link;
                            let credentials = credentials;
                            let sender = direct_done_tx.clone();
                            tokio::spawn(async move {
                                let relay_bound = timeout(SECONDARY_RELAY_SIGNAL_WAIT, async {
                                    loop {
                                        match link.recv().await {
                                            Ok(peno_protocol::app::HostFrame::Phone(
                                                peno_protocol::app::PhoneFrame::PairingStatus { relay_bound },
                                            )) => return relay_bound,
                                            Ok(_) => continue,
                                            Err(_) => return false,
                                        }
                                    }
                                })
                                .await
                                .unwrap_or(false);
                                let _ = sender.send((link, credentials, relay_bound));
                            });
                            direct_awaiting_signal = true;
                        } else {
                            clear_confirm(&confirm, false);
                            break Ok((*link, credentials));
                        }
                    } else {
                        drop(link);
                    }
                }
                Some(DirectEvent::PairFailed { pairing_id, failure }) => {
                    if pairing_id == offer.pairing_id {
                        direct.remove_pending(&offer.pairing_id);
                        direct_pending = false;
                        clear_confirm(&confirm, true);
                        if relay_handle.is_none() || !relay_active {
                            emit(PairTaskEvent::Completed {
                                outcome: PairOutcome::Failed(failure),
                            });
                            return;
                        }
                    }
                }
                Some(DirectEvent::Disabled) => {
                    direct.remove_pending(&offer.pairing_id);
                    direct_pending = false;
                    clear_confirm(&confirm, true);
                    if relay_handle.is_none() || !relay_active {
                        emit(PairTaskEvent::Completed {
                            outcome: PairOutcome::Failed(Failure::Address),
                        });
                        return;
                    }
                }
                Some(DirectEvent::Resumed { link, .. }) => drop(link),
                None => return,
            },
            command = commands.recv() => match command {
                Some(PairCommand::Confirm) => {
                    let target = confirm.lock().unwrap_or_else(|error| error.into_inner()).take();
                    match target {
                        Some(ConfirmTarget::Relay(tx)) => {
                            let _ = tx.send(());
                        }
                        Some(ConfirmTarget::Direct(reply)) => {
                            direct_approved.store(true, Ordering::SeqCst);
                            let _ = reply.send(true);
                        }
                        None => {}
                    }
                    emit(PairTaskEvent::Confirmed);
                }
                Some(PairCommand::Cancel) => {
                    direct.remove_pending(&offer.pairing_id);
                    stop_relay(&mut cancel_tx, &mut relay_handle).await;
                    clear_confirm(&confirm, true);
                    clear_confirm(&confirm, false);
                    emit(PairTaskEvent::Completed {
                        outcome: PairOutcome::Cancelled,
                    });
                    return;
                }
                None => {
                    direct.remove_pending(&offer.pairing_id);
                    stop_relay(&mut cancel_tx, &mut relay_handle).await;
                    return;
                }
            },
        }
    };
    match result {
        Ok((link, credentials)) => {
            direct.add_pairing(
                &credentials.pairing_id,
                &credentials.peer_id,
                &credentials.peer_key,
                &credentials.secret,
            );
            if !credentials.token.is_empty() {
                host.relay_tokens
                    .insert(credentials.url.clone(), credentials.token.clone());
                if let Err(error) = save_identity_checked(&dir, &host) {
                    log::error!("peno-daemon: pair token identity save failed: {error}");
                }
            }
            emit(PairTaskEvent::Completed {
                outcome: PairOutcome::Paired { link, credentials },
            });
        }
        Err(error) => {
            emit(PairTaskEvent::Completed {
                outcome: PairOutcome::Failed(error),
            });
        }
    }
}
