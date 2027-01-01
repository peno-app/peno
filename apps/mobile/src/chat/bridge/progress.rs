//! Non-offline pairing states (connecting, SAS verification, reconnecting) for TSX.
//!
//! Rust owns the Link v2 state machine, retry timer, diagnostics and commands;
//! TSX renders the SAS prompt, reconnect reasons, recent activity and actions.

use super::*;
use crate::chat::pairing;
use crate::i18n;

/// One recent-activity line for the reconnect diagnostics panel.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct DiagEntryView {
    pub time: String,
    pub event: String,
}

/// The pairing progress / reconnect state.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ProgressState {
    /// `"connecting"`, `"verify"`, `"waiting"` or `"reconnecting"`.
    pub phase: String,
    /// Compact layout for short screens, large type or an open diagnostics panel.
    pub compact: bool,
    /// Progress title.
    pub title: String,
    /// Progress guidance.
    pub hint: String,
    /// SAS code shown during verification and waiting.
    pub sas_code: String,
    /// SAS confirmation is active.
    pub verifying: bool,
    /// Waiting for the desktop to confirm the SAS code.
    pub waiting: bool,
    /// Confirm button label.
    pub confirm_label: String,
    /// Confirm button accessibility label.
    pub confirm_accessibility: String,
    /// Confirm button accessibility hint.
    pub confirm_hint: String,
    /// Cancel button label.
    pub cancel_label: String,
    /// Reconnecting view is shown.
    pub reconnecting: bool,
    /// Reconnect reason text.
    pub reconnect_reason: String,
    /// Reconnect attempt / retry countdown text.
    pub reconnect_detail: String,
    /// Retry-now button is enabled.
    pub retry_now_enabled: bool,
    /// Retry-now button label.
    pub retry_now_label: String,
    /// Recent-activity toggle label.
    pub log_toggle_label: String,
    /// Recent-activity panel is open.
    pub log_open: bool,
    /// Unpair button label.
    pub forget_label: String,
    /// Recent-activity title.
    pub diag_title: String,
    /// Recent-activity copy button label.
    pub diag_copy_label: String,
    /// Recent-activity copy button is enabled.
    pub diag_copy_enabled: bool,
    /// Recent activity was just copied.
    pub diag_copied: bool,
    /// Entries for the recent-activity panel.
    pub diag_entries: Vec<DiagEntryView>,
    /// Empty recent-activity message.
    pub diag_empty_label: String,
    /// Reduced motion is requested.
    pub reduce_motion: bool,
}

pub(in super::super) fn state() -> ProgressState {
    let chat = chat();
    let phase = chat.phase.get();
    let reconnecting = phase == Phase::Reconnecting;
    let verifying = matches!(phase, Phase::Verify(_));
    let waiting = phase == Phase::Waiting;
    let code = match &phase {
        Phase::Verify(value) => value.clone(),
        Phase::Waiting => chat.approval_code.get(),
        _ => String::new(),
    };
    let reconnect = chat.reconnect.get().unwrap_or_else(ReconnectState::initial);
    let direct_only = chat
        .saved
        .with(|saved| saved.as_ref().is_some_and(|c| c.url.is_empty()));
    let reason = match reconnect.last_error {
        Some(error) if direct_only => i18n::direct_reconnect_reason(error, reconnect.dropped),
        Some(error) => i18n::reconnect_reason(error, reconnect.dropped),
        None if direct_only => tr(
            "Looking for this desktop on the local network…",
            "正在局域网内查找桌面端…",
        ),
        None => tr("Connecting to relay…", "正在连接中继…"),
    };
    let compact = pairing::compact_layout() || chat.diag_open.get();
    let log_open = chat.diag_open.get();
    let diag_entries = chat
        .diag
        .get()
        .into_iter()
        .map(|entry| DiagEntryView {
            time: entry.time,
            event: entry.event.describe(),
        })
        .collect();
    ProgressState {
        phase: match phase {
            Phase::Connecting => "connecting",
            Phase::Verify(_) => "verify",
            Phase::Waiting => "waiting",
            Phase::Reconnecting => "reconnecting",
            _ => "connecting",
        }
        .to_owned(),
        compact,
        title: if reconnecting {
            tr("Reconnecting to your desktop…", "正在重新连接桌面端…").to_owned()
        } else {
            match phase {
                Phase::Verify(_) => i18n::pair_sas_title().to_owned(),
                Phase::Waiting => tr("Confirm on your computer", "请在电脑上确认").to_owned(),
                _ => tr("Connecting…", "正在连接…").to_owned(),
            }
        },
        hint: match phase {
            Phase::Verify(_) => i18n::pair_sas_compare().to_owned(),
            Phase::Waiting => i18n::pair_waiting_hint().to_owned(),
            _ => i18n::pair_connecting_hint().to_owned(),
        },
        sas_code: code,
        verifying,
        waiting,
        confirm_label: i18n::pair_sas_confirm().to_owned(),
        confirm_accessibility: tr("Codes match, confirm connection", "验证码一致，确认连接")
            .to_owned(),
        confirm_hint: i18n::pair_sas_only_if_match().to_owned(),
        cancel_label: if verifying {
            i18n::pair_sas_mismatch().to_owned()
        } else {
            i18n::cancel().to_owned()
        },
        reconnecting,
        reconnect_reason: reason.to_owned(),
        reconnect_detail: i18n::reconnect_progress(reconnect.attempt, reconnect.retry_ms),
        retry_now_enabled: reconnect.retry_ms != 0,
        retry_now_label: tr("Retry now", "立即重试").to_owned(),
        log_toggle_label: if log_open {
            tr("Hide recent activity", "收起最近日志").to_owned()
        } else {
            tr("Show recent activity", "查看最近日志").to_owned()
        },
        log_open,
        forget_label: tr("Unpair desktop…", "解除配对…").to_owned(),
        diag_title: tr("Recent activity", "最近日志").to_owned(),
        diag_copy_label: if chat.diag_copied.get() {
            tr("Copied", "已复制").to_owned()
        } else {
            tr("Copy recent activity", "复制最近日志").to_owned()
        },
        diag_copy_enabled: !chat.diag.with(Vec::is_empty),
        diag_copied: chat.diag_copied.get(),
        diag_entries,
        diag_empty_label: tr("No activity yet.", "暂无记录。").to_owned(),
        reduce_motion: reduce_motion(),
    }
}

/// Non-offline pairing state and commands.
#[module]
pub struct Progress;

#[module]
impl Progress {
    /// The live pairing progress state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<ProgressState> {
        let chat = chat();
        computed(move || {
            let _ = chat.phase.get();
            let _ = chat.approval_code.get();
            let _ = chat.reconnect.get();
            let _ = chat.diag_open.get();
            let _ = chat.diag_copied.get();
            let _ = chat.diag.get();
            state()
        })
    }

    /// Confirms the SAS code matches the desktop's code.
    pub fn confirm(_cx: &mut ModuleCx) {
        let chat = chat();
        if let Phase::Verify(value) = chat.phase.get_untracked()
            && let Some(tx) = chat.approval.replace(None)
        {
            chat.approval_code.set(value);
            chat.phase.set(Phase::Waiting);
            let _ = tx.send(());
        }
    }

    /// Cancels the current pairing attempt.
    pub fn cancel(_cx: &mut ModuleCx) {
        chat().disconnect();
    }

    /// Retries the reconnect immediately.
    pub fn retry_now(_cx: &mut ModuleCx) {
        chat().retry_now();
    }

    /// Toggles the recent-activity panel.
    pub fn toggle_log(_cx: &mut ModuleCx) {
        chat().diag_open.update(|open| *open = !*open);
    }

    /// Copies the recent activity log to the clipboard.
    pub fn copy_diag(_cx: &mut ModuleCx) {
        chat().copy_diag();
    }

    /// Confirms unpairing the active desktop.
    pub fn confirm_forget(_cx: &mut ModuleCx) {
        chat().confirm_forget();
    }
}
