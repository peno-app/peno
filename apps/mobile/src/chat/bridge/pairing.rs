//! Offline pairing screen state and commands for the TSX shell.
//!
//! Rust owns the invitation validation, clipboard paste task, Link v2 connection
//! and QR scanner; TSX renders the form and guide.

use super::super::*;
use super::chat;
use crate::chat::pairing;
use crate::i18n;
use crate::scan::ScanTarget;

/// The offline pairing screen state.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PairingState {
    /// Whether the phone is offline (showing the invitation form).
    pub offline: bool,
    /// Current invitation text.
    pub invitation: String,
    /// Last localized error.
    pub error: String,
    /// The invitation parses as a Link v2 pairing code.
    pub valid: bool,
    /// An error is displayed.
    pub failed: bool,
    /// The "How to pair" guide is expanded.
    pub guide_open: bool,
    /// Whether the pairing artwork is visible.
    pub art_visible: bool,
    /// Compact layout for short screens, large type or an open keyboard.
    pub compact: bool,
    /// Horizontal padding of the pairing form.
    pub form_padding: u32,
    /// The software keyboard is visible.
    pub keyboard_open: bool,
    /// Screen title.
    pub title: String,
    /// Guidance under the title.
    pub hint: String,
    /// Primary scan button label.
    pub scan_label: String,
    /// Primary scan button accessibility label.
    pub scan_accessibility: String,
    /// Divider between scanning and pasting.
    pub divider: String,
    /// Pairing-code field placeholder.
    pub placeholder: String,
    /// Pairing-code field label.
    pub code_label: String,
    /// Short paste button label.
    pub paste_short: String,
    /// Connect button label.
    pub connect_label: String,
    /// Connect button accessibility hint.
    pub connect_hint: String,
    /// Valid-code hint.
    pub valid_label: String,
    /// End-to-end encryption trust note.
    pub trust_note: String,
    /// Guide toggle label.
    pub guide_help: String,
    /// Accessibility label of the My desktops button.
    pub devices_label: String,
    /// Accessibility hint of the My desktops button.
    pub devices_hint: String,
    /// My desktops button is disabled.
    pub devices_disabled: bool,
    /// Active desktop label shown while reconnecting.
    pub active_desktop_label: String,
    /// Reconnecting header is shown.
    pub reconnecting: bool,
}

pub(in super::super) fn state() -> PairingState {
    let chat = chat();
    let invitation = chat.invitation.get();
    let error = chat.error.get();
    let valid = !invitation.is_empty() && probe::Invite::parse(&invitation).is_ok();
    let compact = pairing::compact_layout() || keyboard_height() > px(0.);
    PairingState {
        offline: chat.phase.get() == Phase::Offline,
        valid,
        failed: !error.is_empty(),
        invitation,
        error,
        guide_open: chat.pairing_guide_open.get(),
        art_visible: !chat.pairing_guide_open.get() && keyboard_height() == px(0.),
        compact,
        form_padding: if compact {
            16
        } else if chat.phase.get() == Phase::Offline {
            22
        } else {
            24
        },
        keyboard_open: keyboard_height() > px(0.),
        title: i18n::connect_desktop().to_owned(),
        hint: i18n::pair_desktop_hint().to_owned(),
        scan_label: i18n::pair_scan_primary_label().to_owned(),
        scan_accessibility: tr("Scan QR code to connect", "扫码连接电脑").to_owned(),
        divider: i18n::pair_or_paste_divider().to_owned(),
        placeholder: i18n::pair_invite_placeholder().to_owned(),
        code_label: tr("Pairing code", "配对码").to_owned(),
        paste_short: i18n::pair_paste_short().to_owned(),
        connect_label: tr("Connect", "连接").to_owned(),
        connect_hint: i18n::pair_valid_help().to_owned(),
        valid_label: i18n::invite_valid().to_owned(),
        trust_note: i18n::pair_trust_first_note().to_owned(),
        guide_help: i18n::pair_guide_help().to_owned(),
        devices_label: i18n::my_desktops().to_owned(),
        devices_hint: if chat.has_devices() {
            i18n::saved_desktops_hint(chat.device_count())
        } else {
            i18n::switch_desktop().to_owned()
        },
        devices_disabled: !matches!(chat.phase.get(), Phase::Offline | Phase::Reconnecting),
        active_desktop_label: chat.active_desktop_label(),
        reconnecting: chat.phase.get() == Phase::Reconnecting,
    }
}

/// Offline pairing state and commands.
#[module]
pub struct Pairing;

#[module]
impl Pairing {
    /// The live pairing screen state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<PairingState> {
        let chat = chat();
        computed(move || {
            let _ = chat.phase.get();
            let _ = chat.invitation.get();
            let _ = chat.error.get();
            let _ = chat.pairing_guide_open.get();
            let _ = chat.devices.get();
            let _ = chat.device_name.get();
            state()
        })
    }

    /// Replaces the invitation text and clears the error.
    pub fn set_invitation(text: String, _cx: &mut ModuleCx) {
        let chat = chat();
        batch(|| {
            chat.invitation.set(text);
            chat.error.set(String::new());
        });
    }

    /// Clears the invitation text and error.
    pub fn clear_invitation(_cx: &mut ModuleCx) {
        let chat = chat();
        batch(|| {
            chat.invitation.set(String::new());
            chat.error.set(String::new());
        });
    }

    /// Pastes the clipboard into the invitation field, validating it.
    pub fn paste(_cx: &mut ModuleCx) {
        let chat = chat();
        let previous = chat.invitation.get_untracked();
        let answer = clipboard_text();
        spawn(async move {
            let pasted = answer.await.trim().to_owned();
            if chat.invitation.get_untracked() != previous {
                return;
            }
            let message = if probe::Invite::parse(&pasted).is_ok() {
                String::new()
            } else {
                i18n::invitation_error(&pasted).to_owned()
            };
            batch(|| {
                chat.invitation.set(pasted);
                chat.error.set(message);
            });
        });
    }

    /// Submits the invitation (or shows the localized error).
    pub fn connect(_cx: &mut ModuleCx) {
        chat().connect();
    }

    /// Opens the QR scanner.
    pub fn scan(_cx: &mut ModuleCx) {
        chat().scan.launch(ScanTarget::Main);
    }

    /// Opens the My desktops route.
    pub fn open_devices(_cx: &mut ModuleCx) {
        chat().open_devices();
    }

    /// Toggles the pairing guide.
    pub fn toggle_guide(_cx: &mut ModuleCx) {
        chat().pairing_guide_open.update(|open| *open = !*open);
    }
}

/// The existing pairing artwork, mounted in the TSX form.
#[component]
pub fn PairingArt() -> impl IntoElement {
    pairing::pairing_art(|| false)
}

/// The existing collapsible pairing guide, mounted in the TSX form.
#[component]
pub fn PairingGuide() -> impl IntoElement {
    pairing::guide(chat().pairing_guide_open)
}

/// The non-offline pairing states (connecting, verifying, reconnecting), kept in Rust.
#[component]
pub fn PairingProgress() -> impl IntoElement {
    chat().pairing_form(false)
}
