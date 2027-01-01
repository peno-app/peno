//! Local, desktop-initiated installs only. Keep the transient job on the app
//! owner, not a Settings row; detection and saved preferences belong to the daemon.

use std::cell::RefCell;
use std::sync::mpsc;

use nsh_core::prelude::*;
use peno_daemon_api::proxy::ProxyConfig;
use serde_json::json;

use super::{ProviderKind, Store};

#[cfg(any(unix, windows))]
mod attempt;
#[cfg(unix)]
mod native;
#[cfg(any(unix, windows))]
mod npm;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InstallError {
    NodeMissing,
    NodeVersion,
    Verification,
    Network,
    Permission,
    Conflict,
    Failed,
    NotDetected,
    Rescan,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InstallPhase {
    Idle,
    Installing,
    Cancelling,
    Detecting,
    Failed(InstallError),
    Installed,
}

impl InstallPhase {
    pub(crate) fn busy(self) -> bool {
        matches!(self, Self::Installing | Self::Cancelling | Self::Detecting)
    }
}

pub(super) struct InstallJob {
    phase: Signal<InstallPhase>,
    cancel: RefCell<Option<mpsc::Sender<()>>>,
}

impl InstallJob {
    pub(super) fn new() -> Self {
        Self {
            phase: signal(InstallPhase::Idle),
            cancel: RefCell::new(None),
        }
    }
}

pub(crate) fn can_install(kind: ProviderKind) -> bool {
    (cfg!(any(unix, windows)) && kind.npm_package().is_some())
        || (cfg!(unix) && kind.native_release().and_then(|r| r.platform()).is_some())
}

impl Store {
    pub(crate) fn install_phase(&self, kind: ProviderKind) -> Signal<InstallPhase> {
        self.inner.with(|inner| inner.installs[&kind].phase)
    }

    pub(crate) fn cancel_install(&self, kind: ProviderKind) {
        let phase = self.install_phase(kind);
        if phase.get_untracked() == InstallPhase::Installing {
            phase.set(InstallPhase::Cancelling);
            self.inner
                .with(|inner| inner.installs[&kind].cancel.borrow_mut().take());
        }
    }

    pub(crate) fn install_agent(&self, kind: ProviderKind) {
        let phase = self.install_phase(kind);
        if !can_install(kind)
            || phase.get_untracked().busy()
            || self.agent_launch_config(kind).has_command()
            || !self
                .agents_signal()
                .with_untracked(|list| list.iter().any(|a| a.kind == kind && !a.installed))
        {
            return;
        }
        let store = *self;
        let retry_scan = matches!(
            phase.get_untracked(),
            InstallPhase::Failed(InstallError::Rescan | InstallError::NotDetected)
        );
        let proxy = ProxyConfig::from_settings(
            &self.http_proxy_signal().get_untracked(),
            &self.http_proxy_bypass_signal().get_untracked(),
        );
        let (tx, rx) = mpsc::channel();
        self.inner
            .with(|inner| inner.installs[&kind].cancel.replace(Some(tx)));
        phase.set(if retry_scan {
            InstallPhase::Detecting
        } else {
            InstallPhase::Installing
        });
        self.owner.run(move || {
            spawn(async move {
                let outcome = if retry_scan {
                    Ok(())
                } else {
                    #[cfg(any(unix, windows))]
                    let result = blocking(move || attempt::install(kind, proxy, rx))
                        .await
                        .unwrap_or(Err(InstallError::Failed));
                    #[cfg(not(any(unix, windows)))]
                    let result = {
                        let _ = (proxy, rx);
                        Err(InstallError::Failed)
                    };
                    result
                };
                store
                    .inner
                    .with(|inner| inner.installs[&kind].cancel.borrow_mut().take());
                if let Err(error) = outcome {
                    phase.set(if phase.get_untracked() == InstallPhase::Cancelling {
                        InstallPhase::Idle
                    } else {
                        InstallPhase::Failed(error)
                    });
                    return;
                }
                // Publication can win a late cancel. Always reconcile a published command.
                phase.set(InstallPhase::Detecting);
                store
                    .inner
                    .with(|inner| inner.skill_cache.borrow_mut().clear());
                let guard = store.next_rpc_snapshot_guard(true);
                let reply = store.ipc_worker().call("refresh_agents", json!({})).await;
                batch(|| match reply {
                    Ok((result, snapshot)) => {
                        // The rescan confirms this job even if a newer subscription
                        // or command has already updated the rest of the store.
                        let found = match snapshot.as_ref() {
                            Some(snapshot) => snapshot
                                .agents
                                .iter()
                                .any(|a| a.kind == kind && a.installed),
                            None => store
                                .agents_signal()
                                .get_untracked()
                                .iter()
                                .any(|a| a.kind == kind && a.installed),
                        };
                        store.apply_rpc_reply(snapshot, guard);
                        store.set_daemon_error(None);
                        phase.set(match result {
                            Err(_) => InstallPhase::Failed(InstallError::Rescan),
                            Ok(_) if found => InstallPhase::Installed,
                            Ok(_) => InstallPhase::Failed(InstallError::NotDetected),
                        });
                    }
                    Err(error) => {
                        store.set_daemon_error(Some(error));
                        phase.set(InstallPhase::Failed(InstallError::Rescan));
                    }
                });
            });
        });
    }
}
