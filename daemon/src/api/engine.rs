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
}

#[derive(Clone)]
pub struct EngineHandle {
    tx: mpsc::UnboundedSender<EngineCommand>,
    snapshots: watch::Receiver<Option<Arc<StateSnapshot>>>,
}

impl EngineHandle {
    pub fn spawn(dir: PathBuf) -> Result<Self, String> {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (snap_tx, snap_rx) = watch::channel(None);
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
                    loop {
                        tokio::select! {
                            biased;
                            command = rx.recv() => {
                                let Some(command) = command else { break };
                                handle_command(&store, &mut mobile, &mut keep_awake, &mut quota, command, &snap_tx);
                            }
                            results = quota_rx.recv() => {
                                if let Some(results) = results {
                                    quota.finish(&store, results);
                                    quota.tick(&store);
                                    publish_if_dirty(&store, &snap_tx);
                                }
                            }
                            _ = keep_awake_tick.tick() => keep_awake.tick(),
                            _ = quota_tick.tick() => quota.tick(&store),
                            _ = ticker.tick() => {
                                publish_if_dirty(&store, &snap_tx);
                            }
                        }
                    }
                });
            })
            .map_err(|error| format!("cannot start engine thread: {error}"))?;
        Ok(Self {
            tx,
            snapshots: snap_rx,
        })
    }

    pub fn subscribe(&self) -> watch::Receiver<Option<Arc<StateSnapshot>>> {
        self.snapshots.clone()
    }

    pub async fn latest(&self) -> Option<Arc<StateSnapshot>> {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(EngineCommand::Snapshot { reply: tx }).is_err() {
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
            .is_err()
        {
            return None;
        }
        rx.await.ok()
    }

    pub fn mobile_command(
        &self,
        link: u64,
        command: PhoneCommand,
    ) -> oneshot::Receiver<MobileReply> {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(EngineCommand::MobileCommand {
            link,
            command,
            reply: tx,
        });
        rx
    }

    pub fn mobile_frame(
        &self,
        link: u64,
        frame: PhoneFrame,
    ) -> oneshot::Receiver<Result<(), String>> {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(EngineCommand::MobileFrame {
            link,
            frame,
            reply: tx,
        });
        rx
    }

    pub fn mobile_subscribe(&self, link: u64) -> oneshot::Receiver<Option<View>> {
        let (tx, rx) = oneshot::channel();
        let _ = self
            .tx
            .send(EngineCommand::MobileSubscribe { link, reply: tx });
        rx
    }

    pub fn mobile_snapshot(&self, link: u64) -> oneshot::Receiver<Option<View>> {
        let (tx, rx) = oneshot::channel();
        let _ = self
            .tx
            .send(EngineCommand::MobileSnapshot { link, reply: tx });
        rx
    }

    pub fn mobile_usage_view(&self) -> oneshot::Receiver<View> {
        let (tx, rx) = oneshot::channel();
        let _ = self
            .tx
            .send(EngineCommand::MobileUsageSnapshot { reply: tx });
        rx
    }

    pub fn clear_mobile(&self, link: u64) {
        let _ = self.tx.send(EngineCommand::MobileClear { link });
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

struct QuotaRuntime {
    done: mpsc::UnboundedSender<Vec<ProviderQuota>>,
    in_flight: Option<InFlightQuota>,
    next_refresh: Instant,
}

struct InFlightQuota {
    providers: Vec<crate::agent::provider::ProviderKind>,
    deadline: Instant,
}

impl QuotaRuntime {
    fn new(done: mpsc::UnboundedSender<Vec<ProviderQuota>>) -> Self {
        Self {
            done,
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

    fn expire_if_due(&mut self, now: Instant) -> Option<Vec<crate::agent::provider::ProviderKind>> {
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

    fn finish_expired(
        &mut self,
        store: &Store,
        providers: Vec<crate::agent::provider::ProviderKind>,
    ) {
        log::warn!(
            "peno-daemon: quota refresh timed out after {}s for {providers:?}",
            quota::REFRESH_TIMEOUT.as_secs()
        );
        let cards = providers
            .into_iter()
            .map(|provider| ProviderQuota::error(provider, QuotaError::Timeout))
            .collect();
        store.apply_quota_results(cards);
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
        let done = self.done.clone();
        let worker_providers = providers.clone();
        let worker_proxy = store.proxy_config();
        let spawned = std::thread::Builder::new()
            .name("peno-quota".to_owned())
            .spawn(move || {
                let _ = done.send(quota::fetch_providers(
                    &worker_providers,
                    worker_proxy.as_ref(),
                ));
            });
        if spawned.is_err() {
            self.in_flight = None;
            store.finish_quota_refresh();
            let cards = providers
                .iter()
                .map(|provider| ProviderQuota::error(*provider, QuotaError::Network))
                .collect();
            store.apply_quota_results(cards);
            return false;
        }
        true
    }

    fn finish(&mut self, store: &Store, results: Vec<ProviderQuota>) {
        if self.in_flight.is_none() {
            // The batch already hit REFRESH_TIMEOUT and published timeout cards;
            // drop the late worker result rather than overwriting a newer run.
            return;
        }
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

fn handle_command(
    store: &Store,
    mobile: &mut HashMap<u64, SharedWorkspace>,
    keep_awake: &mut crate::power::KeepAwake,
    quota: &mut QuotaRuntime,
    command: EngineCommand,
    snap_tx: &watch::Sender<Option<Arc<StateSnapshot>>>,
) {
    match command {
        EngineCommand::Call {
            method,
            args,
            reply,
        } => {
            let result = api::dispatch(store, &method, args);
            quota.pump(store);
            keep_awake.set_enabled(store.prevent_sleep_signal().get_untracked());
            let snapshot = publish_if_dirty(store, snap_tx);
            let _ = reply.send(CallReply { result, snapshot });
        }
        EngineCommand::Snapshot { reply } => {
            let _ = reply.send(publish_if_dirty(store, snap_tx));
        }
        EngineCommand::MobileCommand {
            link,
            command,
            reply,
        } => {
            if matches!(
                &command,
                PhoneCommand::Quotas {} | PhoneCommand::RefreshQuotas { .. }
            ) {
                quota.pump(store);
            }
            let entry = mobile
                .entry(link)
                .or_insert_with(|| SharedWorkspace::new(0));
            let view = entry.dispatch(*store, command);
            if !matches!(view, View::Error { .. }) {
                publish_if_dirty(store, snap_tx);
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::provider::ProviderKind;

    #[tokio::test(flavor = "current_thread")]
    async fn stuck_quota_batch_expires_into_timeout_and_releases_refresh_slot() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let store = Store::new();
                let (done, _done_rx) = mpsc::unbounded_channel();
                let mut quota = QuotaRuntime::new(done);
                quota.next_refresh = Instant::now() + Duration::from_secs(3600);
                store
                    .quota_refresh_pending_signal()
                    .set(vec![ProviderKind::Codex]);
                assert!(quota.try_start(&store));
                assert_eq!(
                    store.quota_refresh_in_flight_signal().get_untracked(),
                    vec![ProviderKind::Codex]
                );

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
                quota.finish(&store, vec![ProviderQuota::loading(ProviderKind::Codex)]);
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
                assert!(quota.try_start(&store));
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
}
