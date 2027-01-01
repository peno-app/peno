//! Add-desktop sheet state and commands for the TSX devices screen.
//!
//! Rust owns invitation validation, clipboard paste, the QR scanner and the
//! Link v2 fresh-pairing task; TSX renders the modal sheet, form and SAS prompt.

use super::*;
use crate::chat::pairing;
use crate::i18n;
use crate::scan::ScanTarget;

/// The Add desktop sheet's live state.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct AddDesktopState {
    /// Whether the modal sheet is presented.
    pub open: bool,
    /// Current phase: `"offline"`, `"connecting"`, `"verify"` or `"waiting"`.
    pub phase: String,
    /// Current invitation text.
    pub invitation: String,
    /// Last localized error.
    pub error: String,
    /// An error is displayed.
    pub failed: bool,
    /// The invitation parses as a Link v2 pairing code.
    pub valid: bool,
    /// The SAS code shown during verification and waiting.
    pub sas_code: String,
    /// Compact layout for short screens, large type or an open keyboard.
    pub compact: bool,
    /// Horizontal padding of the form.
    pub form_padding: u32,
    /// The software keyboard is visible.
    pub keyboard_open: bool,
    /// The "How to pair" guide is expanded.
    pub guide_open: bool,
    /// Whether the pairing artwork is visible.
    pub art_visible: bool,
    /// Sheet title.
    pub sheet_title: String,
    /// Close button accessibility label.
    pub close_accessibility: String,
    /// Form guidance under the heading.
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
    /// Progress heading.
    pub status_title: String,
    /// Progress guidance.
    pub status_hint: String,
    /// SAS confirmation button label.
    pub confirm_label: String,
    /// SAS confirmation button accessibility label.
    pub confirm_accessibility: String,
    /// SAS confirmation button accessibility hint.
    pub confirm_hint: String,
    /// Cancel button label.
    pub cancel_label: String,
    /// Waiting for the desktop to confirm.
    pub waiting: bool,
    /// SAS comparison is active.
    pub verifying: bool,
    /// Reduced motion is requested.
    pub reduce_motion: bool,
}

pub(in super::super) fn state() -> AddDesktopState {
    let chat = chat();
    let invitation = chat.add_invitation.get();
    let error = chat.add_error.get();
    let phase = chat.add_phase.get();
    let phase_name = match phase {
        Phase::Offline => "offline",
        Phase::Connecting => "connecting",
        Phase::Verify(_) => "verify",
        Phase::Waiting => "waiting",
        _ => "connecting",
    };
    let verifying = matches!(phase, Phase::Verify(_));
    let waiting = matches!(phase, Phase::Waiting);
    let code = match &phase {
        Phase::Verify(value) => value.clone(),
        Phase::Waiting => chat.add_code.get(),
        _ => String::new(),
    };
    let compact = pairing::compact_layout() || (chat.add_open.get() && window().height < px(760.));
    let keyboard_open = keyboard_height() > px(0.);
    let failed = !error.is_empty();
    let valid = !invitation.is_empty() && probe::Invite::parse(&invitation).is_ok();
    AddDesktopState {
        open: chat.add_open.get(),
        phase: phase_name.to_owned(),
        invitation,
        error,
        failed,
        valid,
        sas_code: code,
        compact: compact || keyboard_open,
        form_padding: if compact { 16 } else { 22 },
        keyboard_open,
        guide_open: chat.pairing_guide_open.get(),
        art_visible: !chat.pairing_guide_open.get() && keyboard_height() == px(0.),
        sheet_title: tr("Add desktop", "添加电脑").to_owned(),
        close_accessibility: i18n::cancel().to_owned(),
        hint: i18n::pair_add_hint().to_owned(),
        scan_label: i18n::pair_scan_primary_label().to_owned(),
        scan_accessibility: tr("Scan QR code to connect", "扫码连接电脑").to_owned(),
        divider: i18n::pair_or_paste_divider().to_owned(),
        placeholder: i18n::pair_invite_placeholder().to_owned(),
        code_label: tr("Pairing code", "配对码").to_owned(),
        paste_short: i18n::pair_paste_short().to_owned(),
        connect_label: tr("Connect", "连接").to_owned(),
        connect_hint: i18n::pair_valid_help().to_owned(),
        valid_label: i18n::invite_valid().to_owned(),
        trust_note: i18n::pair_trust_note().to_owned(),
        status_title: match phase {
            Phase::Verify(_) => i18n::pair_sas_title().to_owned(),
            Phase::Waiting => tr("Confirm on your computer", "请在电脑上确认").to_owned(),
            _ => tr("Connecting…", "正在连接…").to_owned(),
        },
        status_hint: match phase {
            Phase::Verify(_) => i18n::pair_sas_compare().to_owned(),
            Phase::Waiting => i18n::pair_waiting_hint().to_owned(),
            _ => i18n::pair_connecting_hint().to_owned(),
        },
        confirm_label: i18n::pair_sas_confirm().to_owned(),
        confirm_accessibility: tr("Codes match, confirm connection", "验证码一致，确认连接")
            .to_owned(),
        confirm_hint: i18n::pair_sas_only_if_match().to_owned(),
        cancel_label: if verifying {
            i18n::pair_sas_mismatch().to_owned()
        } else {
            i18n::cancel().to_owned()
        },
        waiting,
        verifying,
        reduce_motion: reduce_motion(),
    }
}

/// Add-desktop sheet state and commands.
#[module]
pub struct AddDesktop;

#[module]
impl AddDesktop {
    /// The live Add desktop sheet state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<AddDesktopState> {
        let chat = chat();
        computed(move || {
            let _ = chat.add_open.get();
            let _ = chat.add_phase.get();
            let _ = chat.add_invitation.get();
            let _ = chat.add_error.get();
            let _ = chat.add_code.get();
            let _ = chat.pairing_guide_open.get();
            state()
        })
    }

    /// Replaces the invitation text and clears the error.
    pub fn set_invitation(text: String, _cx: &mut ModuleCx) {
        let chat = chat();
        batch(|| {
            chat.add_invitation.set(text);
            chat.add_error.set(String::new());
        });
    }

    /// Clears the invitation text and error.
    pub fn clear_invitation(_cx: &mut ModuleCx) {
        let chat = chat();
        batch(|| {
            chat.add_invitation.set(String::new());
            chat.add_error.set(String::new());
        });
    }

    /// Pastes the clipboard into the invitation field, validating it.
    pub fn paste(_cx: &mut ModuleCx) {
        let chat = chat();
        let previous = chat.add_invitation.get_untracked();
        let answer = clipboard_text();
        spawn(async move {
            let pasted = answer.await.trim().to_owned();
            if chat.add_invitation.get_untracked() != previous {
                return;
            }
            let message = if probe::Invite::parse(&pasted).is_ok() {
                String::new()
            } else {
                i18n::invitation_error(&pasted).to_owned()
            };
            batch(|| {
                chat.add_invitation.set(pasted);
                chat.add_error.set(message);
            });
        });
    }

    /// Submits the invitation (or shows the localized error).
    pub fn connect(_cx: &mut ModuleCx) {
        chat().connect_add();
    }

    /// Opens the QR scanner for adding a desktop.
    pub fn scan(_cx: &mut ModuleCx) {
        chat().scan.launch(ScanTarget::AddDesktop);
    }

    /// Confirms the SAS code matches the desktop's code.
    pub fn confirm(_cx: &mut ModuleCx) {
        let chat = chat();
        if let Phase::Verify(value) = chat.add_phase.get_untracked()
            && let Some(tx) = chat.add_approval.replace(None)
        {
            chat.add_code.set(value);
            chat.add_phase.set(Phase::Waiting);
            let _ = tx.send(());
        }
    }

    /// Cancels the current pairing attempt, returning to the form.
    pub fn cancel(_cx: &mut ModuleCx) {
        chat().stop_add_attempt();
    }

    /// Closes the Add desktop sheet.
    pub fn close(_cx: &mut ModuleCx) {
        chat().close_add();
    }

    /// Toggles the pairing guide.
    pub fn toggle_guide(_cx: &mut ModuleCx) {
        chat().pairing_guide_open.update(|open| *open = !*open);
    }
}
