//! Daemon-side session engine: owns the headless `Store` and serializes all
//! access on one runtime thread. Local and relay clients submit commands and
//! receive snapshots from a watch channel.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use peno_protocol::app::{Command as PhoneCommand, PhoneFrame, View};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot, watch};

use crate::agent::provider::ProviderKind;
use crate::api;
use crate::quota::{self, ProviderQuota, QuotaError};
use crate::state::Store;
use crate::state::mobile::SharedWorkspace;
use crate::state::snapshot::StateSnapshot;

pub struct CallReply {
    pub result: Result<Value, String>,
    pub snapshot: Arc<StateSnapshot>,
}

pub struct MobileReply {
    pub view: View,
}

pub enum EngineCommand {
    Call {
        method: String,
        args: Value,
        reply: oneshot::Sender<CallReply>,
    },
    Snapshot {
        reply: oneshot::Sender<Arc<StateSnapshot>>,
    },
    MobileCommand {
        link: u64,
        command: PhoneCommand,
        reply: oneshot::Sender<MobileReply>,
    },
    MobileFrame {
        link: u64,
        frame: PhoneFrame,
        reply: oneshot::Sender<Result<(), String>>,
    },
    MobileSubscribe {
        link: u64,
        reply: oneshot::Sender<Option<View>>,
    },
    MobileSnapshot {
        link: u64,
        reply: oneshot::Sender<Option<View>>,
    },
    MobileUsageSnapshot {
        reply: oneshot::Sender<View>,
    },
    MobileClear {
        link: u64,
    },
    FlushSave {
        reply: oneshot::Sender<()>,
    },
}

struct BlockingDone {
    result: crate::api::BlockingResult,
    reply: oneshot::Sender<CallReply>,
}

pub const ENGINE_COMMAND_CAPACITY: usize = 1024;

#[derive(Clone)]
pub struct EngineHandle {
    tx: mpsc::Sender<EngineCommand>,
    snapshots: watch::Receiver<Option<Arc<StateSnapshot>>>,
    changes: watch::Receiver<u64>,
}

impl EngineHandle {
    pub fn spawn(dir: PathBuf) -> Result<Self, String> {
        let (tx, mut rx) = mpsc::channel::<EngineCommand>(ENGINE_COMMAND_CAPACITY);
        let (blocking_tx, mut blocking_rx) = mpsc::channel::<BlockingDone>(ENGINE_COMMAND_CAPACITY);
        let (snap_tx, snap_rx) = watch::channel(None);
        let (change_tx, change_rx) = watch::channel(0_u64);
        std::thread::Builder::new()
            .name("peno-engine".to_owned())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => runtime,
                    Err(error) => {
                        log::error!("peno-daemon: cannot start engine runtime: {error}");
                        return;
                    }
                };
                let local = tokio::task::LocalSet::new();
                local.block_on(&runtime, async move {
                    crate::compat::set_data_dir(Some(dir));
                    let store = Store::new();
                    let mut keep_awake = crate::power::KeepAwake::new();
                    keep_awake.set_enabled(store.prevent_sleep_signal().get_untracked());
                    let (quota_tx, mut quota_rx) = mpsc::unbounded_channel();
                    let mut quota = QuotaRuntime::new(quota_tx);
                    quota.start(&store);
                    let initial = Arc::new(store.snapshot());
                    let _ = snap_tx.send(Some(initial));
                    crate::compat::take_dirty();
                    let mut last_dirty_generation = crate::compat::dirty_generation();
                    let mut dirty_revision = 0_u64;
                    let mut mobile: HashMap<u64, SharedWorkspace> = HashMap::new();
                    let mut ticker = tokio::time::interval(Duration::from_millis(16));
                    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                    let mut keep_awake_tick =
                        tokio::time::interval(crate::power::TICK_INTERVAL);
                    keep_awake_tick
                        .set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                    let mut quota_tick = tokio::time::interval(Duration::from_secs(1));
                    quota_tick
                        .set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                    // Re-check cached model catalogs periodically so long-lived daemons
                    // notice TTL expiry and local provider config changes without a picker.
                    let mut catalog_tick = tokio::time::interval_at(
                        tokio::time::Instant::now() + Duration::from_secs(60),
                        Duration::from_secs(60),
                    );
                    catalog_tick
                        .set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                    loop {
                        tokio::select! {
                            biased;
                            command = rx.recv() => {
                                let Some(command) = command else { break };
                                handle_command(&store, &mut mobile, &mut keep_awake, &mut quota, command, &snap_tx, &blocking_tx);
                            }
                            Some(done) = blocking_rx.recv() => {
                                handle_blocking_done(&store, &mut keep_awake, &mut quota, &snap_tx, done);
                            }
                            Some((generation, update)) = quota_rx.recv() => {
                                quota.receive(&store, generation, update);
                                publish_dirty_if_subscribed(&store, &snap_tx);
                            }
                            _ = keep_awake_tick.tick() => keep_awake.tick(),
                            _ = quota_tick.tick() => quota.tick(&store),
                            _ = catalog_tick.tick() => store.revalidate_agent_catalogs(),
                            _ = ticker.tick() => {
                                store.flush_pending_save_if_due();
                                let generation = crate::compat::dirty_generation();
                                if generation != last_dirty_generation {
                                    last_dirty_generation = generation;
                                    dirty_revision = dirty_revision.wrapping_add(1);
                                    let _ = change_tx.send(dirty_revision);
                                }
                                publish_dirty_if_subscribed(&store, &snap_tx);
                            }
                        }
                    }
                    store.flush_pending_save_on_shutdown();
                });
            })
            .map_err(|error| format!("cannot start engine thread: {error}"))?;
        Ok(Self {
            tx,
            snapshots: snap_rx,
            changes: change_rx,
        })
    }

    pub fn subscribe(&self) -> watch::Receiver<Option<Arc<StateSnapshot>>> {
        self.snapshots.clone()
    }

    /// Wake-up signal for remote views: bumps once per engine tick that
    /// observed a state mutation, never while the daemon is idle.
    pub fn subscribe_changes(&self) -> watch::Receiver<u64> {
        self.changes.clone()
    }

    pub(crate) async fn closed(&self) {
        self.tx.closed().await;
    }

    pub async fn latest(&self) -> Option<Arc<StateSnapshot>> {
        let (tx, rx) = oneshot::channel();
        if self
            .tx
            .send(EngineCommand::Snapshot { reply: tx })
            .await
            .is_err()
        {
            return None;
        }
        rx.await.ok()
    }

    pub async fn call(&self, method: String, args: Value) -> Option<CallReply> {
        let (tx, rx) = oneshot::channel();
        if self
            .tx
            .send(EngineCommand::Call {
                method,
                args,
                reply: tx,
            })
            .await
            .is_err()
        {
            return None;
        }
        rx.await.ok()
    }

    pub async fn mobile_command(&self, link: u64, command: PhoneCommand) -> Option<MobileReply> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(EngineCommand::MobileCommand {
                link,
                command,
                reply: tx,
            })
            .await
            .ok()?;
        rx.await.ok()
    }

    pub async fn mobile_frame(&self, link: u64, frame: PhoneFrame) -> Option<Result<(), String>> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(EngineCommand::MobileFrame {
                link,
                frame,
                reply: tx,
            })
            .await
            .ok()?;
        rx.await.ok()
    }

    pub async fn mobile_subscribe(&self, link: u64) -> Option<View> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(EngineCommand::MobileSubscribe { link, reply: tx })
            .await
            .ok()?;
        rx.await.ok().flatten()
    }

    pub async fn mobile_snapshot(&self, link: u64) -> Option<View> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(EngineCommand::MobileSnapshot { link, reply: tx })
            .await
            .ok()?;
        rx.await.ok().flatten()
    }

    pub async fn mobile_usage_view(&self) -> Result<View, String> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(EngineCommand::MobileUsageSnapshot { reply: tx })
            .await
            .map_err(|_| "engine closed".to_owned())?;
        rx.await.map_err(|_| "engine closed".to_owned())
    }

    /// Best-effort cleanup when a link is removed; dropping it under extreme
    /// queue pressure only leaves a stale mobile workspace cache until restart.
    pub fn clear_mobile(&self, link: u64) {
        let _ = self.tx.try_send(EngineCommand::MobileClear { link });
    }

    /// Flush pending debounced persistence before the daemon process exits.
    pub async fn flush_save(&self) {
        let (tx, rx) = oneshot::channel();
        if self
            .tx
            .send(EngineCommand::FlushSave { reply: tx })
            .await
            .is_ok()
        {
            let _ = rx.await;
        }
    }
}

fn publish_if_dirty(
    store: &Store,
    snap_tx: &watch::Sender<Option<Arc<StateSnapshot>>>,
) -> Arc<StateSnapshot> {
    if crate::compat::take_dirty() {
        let snapshot = Arc::new(store.snapshot());
        let _ = snap_tx.send(Some(snapshot.clone()));
        return snapshot;
    }
    if let Some(existing) = snap_tx.borrow().as_ref().cloned() {
        return existing;
    }
    let snapshot = Arc::new(store.snapshot());
    let _ = snap_tx.send(Some(snapshot.clone()));
    snapshot
}

/// Background ticks publish desktop snapshots only while at least one local
/// client is subscribed. With the desktop app closed (phone-only remote use),
/// building the full state tree every tick is wasted work; keep the dirty flag
/// until a subscriber asks for the current snapshot instead.
fn publish_dirty_if_subscribed(store: &Store, snap_tx: &watch::Sender<Option<Arc<StateSnapshot>>>) {
    if snap_tx.receiver_count() == 0 {
        return;
    }
    publish_if_dirty(store, snap_tx);
}

enum QuotaUpdate {
    Configured(ProviderKind),
    Finished(Vec<ProviderQuota>),
}

struct QuotaRuntime {
    updates: mpsc::UnboundedSender<(u64, QuotaUpdate)>,
    generation: u64,
    in_flight: Option<InFlightQuota>,
    next_refresh: Instant,
}

struct InFlightQuota {
    providers: Vec<ProviderKind>,
    deadline: Instant,
}

impl QuotaRuntime {
    fn new(updates: mpsc::UnboundedSender<(u64, QuotaUpdate)>) -> Self {
        Self {
            updates,
            generation: 0,
            in_flight: None,
            next_refresh: Instant::now(),
        }
    }

    fn start(&mut self, store: &Store) {
        self.try_start(store);
    }

    fn tick(&mut self, store: &Store) {
        if let Some(expired) = self.expire_if_due(Instant::now()) {
            store.finish_quota_refresh();
            self.finish_expired(store, expired);
        }
        self.try_start(store);
    }

    fn pump(&mut self, store: &Store) {
        self.try_start(store);
    }

    fn expire_if_due(&mut self, now: Instant) -> Option<Vec<ProviderKind>> {
        let expired = self
            .in_flight
            .as_ref()
            .is_some_and(|batch| now >= batch.deadline);
        if !expired {
            return None;
        }
        let batch = self.in_flight.take().expect("expired batch present");
        Some(batch.providers)
    }

    fn finish_expired(&mut self, store: &Store, providers: Vec<ProviderKind>) {
        log::warn!(
            "peno-daemon: quota refresh timed out after {}s for {providers:?}",
            quota::REFRESH_TIMEOUT.as_secs()
        );
        store.fail_known_quotas(&providers, QuotaError::Timeout);
    }

    fn try_start(&mut self, store: &Store) -> bool {
        if self.in_flight.is_some() {
            return false;
        }
        let due = Instant::now() >= self.next_refresh;
        let pending = store.take_quota_refresh_pending();
        let providers = if due {
            let enabled = store.quota_enabled_providers();
            self.next_refresh = Instant::now() + quota::REFRESH_INTERVAL;
            enabled
        } else {
            pending
        };
        if providers.is_empty() {
            return false;
        }
        self.in_flight = Some(InFlightQuota {
            providers: providers.clone(),
            deadline: Instant::now() + quota::REFRESH_TIMEOUT,
        });
        store.begin_quota_refresh(&providers);
        self.generation += 1;
        let generation = self.generation;
        let updates = self.updates.clone();
        let worker_proxy = store.proxy_config();
        let spawned = std::thread::Builder::new()
            .name("peno-quota".to_owned())
            .spawn(move || {
                let results = quota::fetch_reporting(&providers, worker_proxy.as_ref(), |kind| {
                    let _ = updates.send((generation, QuotaUpdate::Configured(kind)));
                });
                let _ = updates.send((generation, QuotaUpdate::Finished(results)));
            });
        if spawned.is_err() {
            let batch = self.in_flight.take().expect("batch just started");
            store.finish_quota_refresh();
            store.fail_known_quotas(&batch.providers, QuotaError::Network);
            return false;
        }
        true
    }

    fn receive(&mut self, store: &Store, generation: u64, update: QuotaUpdate) {
        // A timed-out worker can report discovery or results after a retry has begun.
        if generation != self.generation || self.in_flight.is_none() {
            return;
        }
        match update {
            QuotaUpdate::Configured(kind) => store.quota_account_found(kind),
            QuotaUpdate::Finished(results) => {
                self.finish(store, results);
                self.tick(store);
            }
        }
    }

    fn finish(&mut self, store: &Store, results: Vec<ProviderQuota>) {
        self.in_flight = None;
        store.finish_quota_refresh();
        let retry_after_ms = results.iter().filter_map(|card| card.retry_after_ms).max();
        let retry_after = retry_after_ms.map(Duration::from_millis).or_else(|| {
            results
                .iter()
                .any(|card| {
                    card.error
                        .as_ref()
                        .is_some_and(|error| matches!(error, QuotaError::RateLimited { .. }))
                })
                .then_some(Duration::from_secs(60))
        });
        if let Some(delay) = retry_after {
            self.next_refresh = self.next_refresh.max(Instant::now() + delay);
        }
        store.apply_quota_results(results);
    }
}

fn finish_call(
    store: &Store,
    quota: &mut QuotaRuntime,
    keep_awake: &mut crate::power::KeepAwake,
    snap_tx: &watch::Sender<Option<Arc<StateSnapshot>>>,
    result: Result<Value, String>,
    reply: oneshot::Sender<CallReply>,
) {
    store.flush_pending_save_if_due();
    quota.pump(store);
    keep_awake.set_enabled(store.prevent_sleep_signal().get_untracked());
    let snapshot = publish_if_dirty(store, snap_tx);
    let _ = reply.send(CallReply { result, snapshot });
}

fn handle_blocking_done(
    store: &Store,
    keep_awake: &mut crate::power::KeepAwake,
    quota: &mut QuotaRuntime,
    snap_tx: &watch::Sender<Option<Arc<StateSnapshot>>>,
    done: BlockingDone,
) {
    let result = api::finish_blocking(store, done.result);
    finish_call(store, quota, keep_awake, snap_tx, result, done.reply);
}

fn handle_command(
    store: &Store,
    mobile: &mut HashMap<u64, SharedWorkspace>,
    keep_awake: &mut crate::power::KeepAwake,
    quota: &mut QuotaRuntime,
    command: EngineCommand,
    snap_tx: &watch::Sender<Option<Arc<StateSnapshot>>>,
    blocking_tx: &mpsc::Sender<BlockingDone>,
) {
    match command {
        EngineCommand::Call {
            method,
            args,
            reply,
        } => match api::prepare_blocking(store, &method, &args) {
            Some(api::BlockingPlan::Immediate(result)) => {
                finish_call(store, quota, keep_awake, snap_tx, result, reply);
            }
            Some(api::BlockingPlan::Spawn(work)) => {
                let blocking_tx = blocking_tx.clone();
                tokio::task::spawn_local(async move {
                    let result = tokio::task::spawn_blocking(move || api::run_blocking(work))
                        .await
                        .unwrap_or_else(|error| {
                            api::BlockingResult::Failed(format!("blocking task failed: {error}"))
                        });
                    let _ = blocking_tx.send(BlockingDone { result, reply }).await;
                });
            }
            None => {
                let result = api::dispatch(store, &method, args);
                finish_call(store, quota, keep_awake, snap_tx, result, reply);
            }
        },
        EngineCommand::Snapshot { reply } => {
            let _ = reply.send(publish_if_dirty(store, snap_tx));
        }
        EngineCommand::MobileCommand {
            link,
            command,
            reply,
        } => {
            let entry = mobile
                .entry(link)
                .or_insert_with(|| SharedWorkspace::new(0));
            let view = entry.dispatch(*store, command);
            if matches!(view, View::Usage { .. }) {
                // Dispatch queues the phone's refresh; start it before the next timer tick.
                quota.pump(store);
            }
            if !matches!(view, View::Error { .. }) {
                publish_dirty_if_subscribed(store, snap_tx);
            }
            let _ = reply.send(MobileReply { view });
        }
        EngineCommand::MobileFrame { link, frame, reply } => {
            let entry = mobile
                .entry(link)
                .or_insert_with(|| SharedWorkspace::new(0));
            let result = match entry.receive_phone_frame(frame) {
                Ok(()) => Ok(()),
                Err(error) => {
                    entry.clear_incoming_attachments();
                    Err(format!("{error:?}"))
                }
            };
            let _ = reply.send(result);
        }
        EngineCommand::MobileSubscribe { link, reply } => {
            let entry = mobile
                .entry(link)
                .or_insert_with(|| SharedWorkspace::new(0));
            let view = entry.dispatch(*store, PhoneCommand::Workspaces {});
            let _ = reply.send(matches!(view, View::Workspaces { .. }).then_some(view));
        }
        EngineCommand::MobileSnapshot { link, reply } => {
            let view = mobile.get_mut(&link).map(|entry| entry.snapshot(*store));
            let _ = reply.send(view);
        }
        EngineCommand::MobileUsageSnapshot { reply } => {
            let _ = reply.send(crate::state::mobile::SharedWorkspace::usage_view(*store));
        }
        EngineCommand::MobileClear { link } => {
            mobile.remove(&link);
        }
        EngineCommand::FlushSave { reply } => {
            store.flush_pending_save_on_shutdown();
            let _ = reply.send(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "current_thread")]
    async fn stuck_quota_batch_expires_into_timeout_and_releases_refresh_slot() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let store = Store::new();
                let (done, _done_rx) = mpsc::unbounded_channel();
                let mut quota = QuotaRuntime::new(done);
                quota.next_refresh = Instant::now() + Duration::from_secs(3600);
                // Drive the worker events explicitly, without accessing local credentials.
                let providers = vec![ProviderKind::Codex, ProviderKind::Claude];
                store.begin_quota_refresh(&providers);
                quota.in_flight = Some(InFlightQuota {
                    providers,
                    deadline: Instant::now() + quota::REFRESH_TIMEOUT,
                });
                quota.receive(&store, 0, QuotaUpdate::Configured(ProviderKind::Codex));

                // Before the deadline nothing expires.
                assert!(quota.expire_if_due(Instant::now()).is_none());
                assert!(quota.in_flight.is_some());

                // Past REFRESH_TIMEOUT the batch is released and its card becomes timeout.
                let expired = quota.expire_if_due(Instant::now() + quota::REFRESH_TIMEOUT);
                let Some(expired) = expired else {
                    panic!("stuck batch should expire");
                };
                store.finish_quota_refresh();
                quota.finish_expired(&store, expired);
                assert!(quota.in_flight.is_none());
                assert!(
                    store
                        .quota_refresh_in_flight_signal()
                        .get_untracked()
                        .is_empty()
                );
                let codex = store
                    .quotas_signal()
                    .get_untracked()
                    .into_iter()
                    .find(|card| card.provider == ProviderKind::Codex)
                    .expect("codex card");
                assert_eq!(codex.status, quota::QuotaStatus::Error);
                assert_eq!(codex.error, Some(QuotaError::Timeout));

                // Late worker output from the abandoned batch is ignored.
                assert_eq!(store.quotas_signal().get_untracked().len(), 1);
                quota.receive(
                    &store,
                    0,
                    QuotaUpdate::Finished(vec![ProviderQuota::loading(ProviderKind::Codex)]),
                );
                let codex_after_late = store
                    .quotas_signal()
                    .get_untracked()
                    .into_iter()
                    .find(|card| card.provider == ProviderKind::Codex)
                    .expect("codex card");
                assert_eq!(codex_after_late.status, quota::QuotaStatus::Error);

                // A fresh refresh can be requested again immediately even when a
                // card is still marked Loading on a stale in-flight snapshot.
                store.request_quota_refresh(Some(ProviderKind::Codex));
                assert_eq!(
                    store.quota_refresh_pending_signal().get_untracked(),
                    vec![ProviderKind::Codex]
                );
                let retry = store.take_quota_refresh_pending();
                store.begin_quota_refresh(&retry);
                quota.generation += 1;
                quota.in_flight = Some(InFlightQuota {
                    providers: retry,
                    deadline: Instant::now() + quota::REFRESH_TIMEOUT,
                });
                quota.receive(&store, 0, QuotaUpdate::Configured(ProviderKind::Claude));
                quota.receive(&store, 0, QuotaUpdate::Finished(Vec::new()));
                assert!(quota.in_flight.is_some());
                assert_eq!(store.quotas_signal().get_untracked().len(), 1);
            })
            .await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn rpc_call_publishes_once_and_reuses_snapshot_when_clean() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let store = Store::new();
                crate::compat::take_dirty();
                let initial = Arc::new(store.snapshot());
                let (snap_tx, mut snap_rx) = watch::channel(Some(initial.clone()));
                let mut keep_awake = crate::power::KeepAwake::new();
                let (done, _done_rx) = mpsc::unbounded_channel();
                let mut quota = QuotaRuntime::new(done);
                quota.next_refresh = Instant::now() + Duration::from_secs(3600);
                let mut mobile = HashMap::new();
                let (blocking_tx, _blocking_rx) =
                    mpsc::channel::<BlockingDone>(ENGINE_COMMAND_CAPACITY);

                // One mutating RPC: publishes one new snapshot, clears dirty flag,
                // and CallReply shares that exact Arc.
                let (reply_tx, mut reply_rx) = oneshot::channel();
                handle_command(
                    &store,
                    &mut mobile,
                    &mut keep_awake,
                    &mut quota,
                    EngineCommand::Call {
                        method: "set_sidebar_width".to_owned(),
                        args: serde_json::json!({ "width": 333.0 }),
                        reply: reply_tx,
                    },
                    &snap_tx,
                    &blocking_tx,
                );
                assert!(!crate::compat::take_dirty(), "dirty flag consumed by RPC");
                let first = reply_rx.try_recv().expect("reply ready").snapshot;
                assert_eq!(store.sidebar_width_signal().get_untracked(), 333.0);
                assert!(snap_rx.has_changed().unwrap(), "watch notified once");
                let broadcast = snap_rx.borrow_and_update().clone().unwrap();
                assert!(Arc::ptr_eq(&first, &broadcast));
                assert!(!Arc::ptr_eq(&first, &initial));

                // Repeating the same setting is a no-op: no new snapshot Arc and
                // no watch broadcast, while CallResult still gets a snapshot.
                let (reply_tx2, mut reply_rx2) = oneshot::channel();
                handle_command(
                    &store,
                    &mut mobile,
                    &mut keep_awake,
                    &mut quota,
                    EngineCommand::Call {
                        method: "set_sidebar_width".to_owned(),
                        args: serde_json::json!({ "width": 333.0 }),
                        reply: reply_tx2,
                    },
                    &snap_tx,
                    &blocking_tx,
                );
                assert!(!crate::compat::take_dirty());
                let second = reply_rx2.try_recv().expect("reply ready").snapshot;
                assert!(Arc::ptr_eq(&first, &second));
                assert!(!snap_rx.has_changed().unwrap());

                // Pure UI-panel toggles are not part of StateSnapshot.
                crate::compat::take_dirty();
                store.open_settings();
                store.close_settings();
                assert!(
                    !crate::compat::take_dirty(),
                    "settings_open must not dirty snapshot"
                );
            })
            .await;
    }

    #[tokio::test(flavor = "current_thread")]
    async fn background_snapshot_publish_skips_builds_without_subscribers() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let store = Store::new();
                crate::compat::take_dirty();
                let initial = Arc::new(store.snapshot());
                let (snap_tx, snap_rx) = watch::channel(Some(initial.clone()));
                drop(snap_rx);

                store.sidebar_width_signal().set(321.0);
                publish_dirty_if_subscribed(&store, &snap_tx);
                assert!(
                    crate::compat::take_dirty(),
                    "dirty state stays pending while nobody subscribes"
                );
                let stale = snap_tx.borrow().clone().unwrap();
                assert!(Arc::ptr_eq(&stale, &initial));

                // Restore the pending dirty flag consumed by the assertion above,
                // then verify a subscriber wakes the next tick with a fresh snapshot.
                store.sidebar_width_signal().update(|_| {});
                let mut snap_rx = snap_tx.subscribe();
                publish_dirty_if_subscribed(&store, &snap_tx);
                assert!(!crate::compat::take_dirty());
                assert!(snap_rx.has_changed().unwrap());
                let fresh = snap_rx.borrow_and_update().clone().unwrap();
                assert!(!Arc::ptr_eq(&fresh, &initial));
                assert_eq!(fresh.sidebar_width, 321.0);
            })
            .await;
    }
    #[cfg(unix)]
    #[tokio::test(flavor = "current_thread")]
    async fn blocking_git_rpc_runs_off_the_engine_thread() {
        use std::os::unix::fs::PermissionsExt;
        use std::time::Instant;

        let _guard = crate::env_overrides::test_lock().await;
        let base = std::env::temp_dir().join(format!(
            "peno-daemon-blocking-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let project = base.join("project");
        std::fs::create_dir_all(&project).unwrap();
        let git = base.join("slow-git.sh");
        std::fs::write(
            &git,
            "#!/bin/sh\nsleep 0.25\ncase \"$1\" in\n  for-each-ref) printf 'main\\n';;\n  status) printf '';;\n  *) exit 1;;\nesac\n",
        )
        .unwrap();
        std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
        crate::env_overrides::replace(HashMap::from([(
            "NSH_GIT_BIN".to_owned(),
            git.to_string_lossy().into_owned(),
        )]));

        tokio::task::LocalSet::new()
            .run_until(async {
                let store = Store::new();
                assert!(store.add_workspace(project.clone()));
                let workspace = store.workspaces_signal().get_untracked()[0];
                let (snap_tx, _snap_rx) = watch::channel(Some(Arc::new(store.snapshot())));
                let mut keep_awake = crate::power::KeepAwake::new();
                let (done, _done_rx) = mpsc::unbounded_channel();
                let mut quota = QuotaRuntime::new(done);
                quota.next_refresh = Instant::now() + Duration::from_secs(3600);
                let mut mobile = HashMap::new();
                let (blocking_tx, mut blocking_rx) =
                    mpsc::channel::<BlockingDone>(ENGINE_COMMAND_CAPACITY);

                // Slow git RPC returns control to the engine immediately.
                let (slow_tx, mut slow_rx) = oneshot::channel();
                let started = Instant::now();
                handle_command(
                    &store,
                    &mut mobile,
                    &mut keep_awake,
                    &mut quota,
                    EngineCommand::Call {
                        method: "load_branch_environment".to_owned(),
                        args: serde_json::json!({ "workspace": workspace.id }),
                        reply: slow_tx,
                    },
                    &snap_tx,
                    &blocking_tx,
                );
                assert!(started.elapsed() < Duration::from_millis(150));

                // A second RPC still replies while the git command is running.
                let (fast_tx, mut fast_rx) = oneshot::channel();
                handle_command(
                    &store,
                    &mut mobile,
                    &mut keep_awake,
                    &mut quota,
                    EngineCommand::Call {
                        method: "set_sidebar_width".to_owned(),
                        args: serde_json::json!({ "width": 300.0 }),
                        reply: fast_tx,
                    },
                    &snap_tx,
                    &blocking_tx,
                );
                assert!(fast_rx.try_recv().is_ok());

                let done = tokio::time::timeout(Duration::from_secs(5), blocking_rx.recv())
                    .await
                    .expect("blocking RPC finishes")
                    .expect("blocking done");
                handle_blocking_done(&store, &mut keep_awake, &mut quota, &snap_tx, done);
                let reply = slow_rx.try_recv().expect("slow reply ready");
                let value = reply.result.expect("branch environment");
                assert_eq!(value["branches"][0], "main");
                assert_eq!(value["status"]["dirty_files"], 0);
                assert!(started.elapsed() >= Duration::from_millis(450));
            })
            .await;

        crate::env_overrides::replace(HashMap::new());
        let _ = std::fs::remove_dir_all(&base);
    }
}
