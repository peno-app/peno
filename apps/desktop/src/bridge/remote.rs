//! Remote connection page state and commands.

use nsh_core::element::computed;
use nsh_core::prelude::*;
use peno_daemon_api::local::{DeviceInfo, DevicePhase};
use peno_link::Failure;

use super::store;
use crate::remote::{
    Phase, Share, device_detail_line, device_latency_text, device_latency_tone, device_phase,
    device_status_text, device_status_tone, phone_display_name, qr_markup,
};
use crate::state::{
    DEVICE_NAME_MAX_CHARS, ROUTE_NAME_MAX_CHARS, RelaySelection, RouteInputError, Store,
};

/// One paired phone.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PairedDevice {
    /// Link id.
    pub id: u32,
    /// Pairing id, stable across reconnects.
    pub key: String,
    /// Alias, own name or model.
    pub name: String,
    /// Model, system and transport.
    pub detail: String,
    /// Connection status.
    pub status: String,
    /// Theme token of `status`.
    pub tone: String,
    /// Fresh round-trip time.
    pub latency: Option<String>,
    /// Theme token of `latency`.
    pub latency_tone: Option<String>,
    /// The pairing is no longer valid.
    pub repair: bool,
    /// A reconnect can be requested.
    pub retry: bool,
}

/// One custom relay route.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct Route {
    /// Route id.
    pub id: String,
    /// Name.
    pub name: String,
    /// Relay address.
    pub url: String,
}

/// What the remote page shows.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct RemoteState {
    /// This computer's name.
    pub device_name: String,
    /// System, version and connection summary.
    pub device_info: String,
    /// `off`, `connecting`, `invite`, `copied`, `copyFailed`, `verify`,
    /// `confirmed` or `failed`.
    pub phase: String,
    /// Pairing is in progress.
    pub busy: bool,
    /// What the current phase asks of the user.
    pub status: String,
    /// The pairing code expired.
    pub expired: bool,
    /// Verification code to compare.
    pub code: String,
    /// The invitation as a QR code in SVG.
    pub qr: Option<String>,
    /// Paired phones.
    pub devices: Vec<PairedDevice>,
    /// Custom routes.
    pub routes: Vec<Route>,
    /// Selected route id; empty for the official relay.
    pub selected_route: String,
    /// Phones may connect on this network.
    pub lan_access: bool,
    /// The computer stays awake.
    pub prevent_sleep: bool,
    /// Longest computer name or phone alias.
    pub device_name_max: u32,
    /// Longest route name.
    pub route_name_max: u32,
}

fn share() -> Share {
    crate::ui::remote_share(store())
}

fn paired_device(device: &DeviceInfo, index: usize, now_ms: i64) -> PairedDevice {
    let name = phone_display_name(device, index);
    let phase = device_phase(device);
    PairedDevice {
        id: u32::try_from(device.link_id).unwrap_or(u32::MAX),
        key: device.pairing_id.clone(),
        detail: device_detail_line(device, &name, now_ms),
        status: device_status_text(device, now_ms),
        tone: device_status_tone(device).to_owned(),
        latency: device_latency_text(device, now_ms),
        latency_tone: device_latency_tone(device, now_ms).map(str::to_owned),
        repair: phase == DevicePhase::AuthFailed,
        retry: matches!(phase, DevicePhase::Unreachable | DevicePhase::Retrying),
        name,
    }
}

fn phase_name(phase: &Phase) -> &'static str {
    match phase {
        Phase::Off => "off",
        Phase::Connecting => "connecting",
        Phase::Invite => "invite",
        Phase::Copied => "copied",
        Phase::CopyFailed => "copyFailed",
        Phase::Verify(_) => "verify",
        Phase::Confirmed => "confirmed",
        Phase::Failed(_) => "failed",
    }
}

fn remote_state(
    store: Store,
    share: Share,
    qr: Option<String>,
    version: Option<&str>,
) -> RemoteState {
    let now_ms = share.now_ms.get();
    let phase = share.phase.get();
    let host = share.host_info.get();
    let mut info = vec![host.os_label];
    if let Some(version) = version {
        info.push(format!("Peno {version}"));
    }
    info.extend(host.model_label);
    info.extend(host.memory_label);
    info.push(share.device_status_label());
    RemoteState {
        device_name: share.display_device_name(),
        device_info: info.join("  ·  "),
        phase: phase_name(&phase).to_owned(),
        busy: share.busy(),
        status: share.status(store),
        expired: matches!(phase, Phase::Failed(Failure::Timeout)),
        code: match phase {
            Phase::Verify(code) => code,
            _ => String::new(),
        },
        qr,
        devices: share.devices.with(|devices| {
            devices
                .iter()
                .enumerate()
                .map(|(index, device)| paired_device(device, index, now_ms))
                .collect()
        }),
        routes: share.relay_lines.with(|lines| {
            lines
                .iter()
                .map(|line| Route {
                    id: line.id.clone(),
                    name: line.name.clone(),
                    url: line.url.clone(),
                })
                .collect()
        }),
        selected_route: match share.selected_relay.get() {
            RelaySelection::Official => String::new(),
            RelaySelection::Custom { id } => id,
        },
        lan_access: store.lan_access_signal().get(),
        prevent_sleep: store.prevent_sleep_signal().get(),
        device_name_max: DEVICE_NAME_MAX_CHARS as u32,
        route_name_max: ROUTE_NAME_MAX_CHARS as u32,
    }
}

/// Remote connection page state and commands.
#[module]
pub struct Remote;

#[module]
impl Remote {
    /// The page's live state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<RemoteState> {
        let store = store();
        let share = share();
        let (version, _) = crate::update::app_version(store.current_version());
        // Encoded once per invitation, not on every clock tick.
        let qr = computed(move || {
            share.invitation_received.get();
            share.phase.get();
            qr_markup(&share.ticket.get())
        });
        computed(move || remote_state(store, share, qr.get(), version.as_deref()))
    }

    /// Renames this computer. Blank restores the system name.
    pub fn rename(name: String, _cx: &mut ModuleCx) {
        share().set_device_name(&name);
    }

    /// Selects a route; empty is the official relay.
    pub fn select_route(id: String, _cx: &mut ModuleCx) {
        share().select_relay(if id.is_empty() {
            RelaySelection::Official
        } else {
            RelaySelection::Custom { id }
        });
    }

    /// Saves a route. Returns `name`, `address` or `duplicate` when invalid.
    pub fn save_route(
        id: Option<String>,
        name: String,
        address: String,
        _cx: &mut ModuleCx,
    ) -> Option<String> {
        let error = share().save_relay_line(id, &name, &address).err()?;
        Some(
            match error {
                RouteInputError::Name => "name",
                RouteInputError::Address => "address",
                RouteInputError::Duplicate => "duplicate",
            }
            .to_owned(),
        )
    }

    /// Deletes a route.
    pub fn remove_route(id: String, _cx: &mut ModuleCx) {
        share().remove_relay_line(&id);
    }

    /// Generates a pairing code.
    pub fn start(_cx: &mut ModuleCx) {
        share().start(store());
    }

    /// Cancels pairing.
    pub fn stop(_cx: &mut ModuleCx) {
        share().stop();
    }

    /// Accepts matching verification codes.
    pub fn confirm(_cx: &mut ModuleCx) {
        share().confirm();
    }

    /// Copies the invitation link.
    pub fn copy_invitation(_cx: &mut ModuleCx) {
        share().copy_invitation();
    }

    /// Sets a phone's alias.
    pub fn set_alias(id: u32, alias: String, _cx: &mut ModuleCx) {
        share().set_alias(u64::from(id), &alias);
    }

    /// Reconnects a phone.
    pub fn retry(id: u32, _cx: &mut ModuleCx) {
        share().retry_device(u64::from(id));
    }

    /// Asks before unpairing a phone.
    pub fn unpair(id: u32, _cx: &mut ModuleCx) {
        let share = share();
        let target = share.devices.with_untracked(|devices| {
            devices
                .iter()
                .enumerate()
                .find(|(_, device)| device.link_id == u64::from(id))
                .map(|(index, device)| {
                    (device.pairing_id.clone(), phone_display_name(device, index))
                })
        });
        if let Some((pairing_id, name)) = target {
            share.run(|| share.confirm_disconnect_device(u64::from(id), pairing_id, name));
        }
    }

    /// Lets paired phones connect on this network.
    pub fn set_lan_access(next: bool, _cx: &mut ModuleCx) {
        store().set_lan_access(next);
    }

    /// Keeps the computer awake.
    pub fn set_prevent_sleep(next: bool, _cx: &mut ModuleCx) {
        store().set_prevent_sleep(next);
    }
}
