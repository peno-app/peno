//! Bridge for the conversation header title/status and session actions menu.
//!
//! Rust owns the live session status, localized labels and action dispatch;
//! TSX renders the header title, status badge and more menu.

use super::super::*;
use super::chat;
use crate::i18n;
use probe::app::Status;

/// The conversation header's live presentation.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct HeaderState {
    pub title: String,
    pub status: String,
    /// `approval`, `running`, `loading` or `muted`.
    pub status_tone: String,
    pub show_dot: bool,
    /// `idle`, `running`, `loading` or `approval`.
    pub dot_tone: String,
    pub menu_visible: bool,
    pub menu_open: bool,
    pub more_label: String,
    pub menu_title: String,
    pub close_label: String,
    pub rename_label: String,
    pub pin_label: String,
    pub archive_label: String,
    pub delete_label: String,
    pub disabled: bool,
}

fn header_state(chat: Chat) -> HeaderState {
    let status = chat.current.with(|session| {
        let Some(session) = session else {
            return String::new();
        };
        if session.status == Status::Idle && session.writable {
            return chat.workspace.with(|workspace| {
                [workspace.as_str(), session.agent.as_str()]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ")
            });
        }
        let access = session_access(session.status, session.writable);
        if session.agent.is_empty() {
            access.to_owned()
        } else {
            format!("{access} · {}", session.agent)
        }
    });
    let current_status = chat.current.get().map(|session| session.status);
    let status_tone = match current_status {
        Some(Status::Approval) => "approval",
        Some(Status::Running) => "running",
        Some(Status::Loading) => "loading",
        _ => "muted",
    };
    let dot_tone = match current_status {
        Some(Status::Approval) => "approval",
        Some(Status::Running) => "running",
        Some(Status::Loading) => "loading",
        _ => "idle",
    };
    let pinned = chat
        .current
        .with(|session| session.as_ref().is_some_and(|s| s.pinned));
    HeaderState {
        title: chat.conversation_title(),
        status,
        status_tone: status_tone.to_owned(),
        show_dot: current_status.is_some_and(|status| status != Status::Idle),
        dot_tone: dot_tone.to_owned(),
        menu_visible: chat.capabilities.with(|c| c.manage) && chat.phase.get() == Phase::Online,
        menu_open: chat.header_menu_open.get(),
        more_label: tr("More", "更多").to_owned(),
        menu_title: tr("Session actions", "会话操作").to_owned(),
        close_label: tr("Close", "关闭").to_owned(),
        rename_label: i18n::rename().to_owned(),
        pin_label: if pinned {
            tr("Unpin session", "取消置顶").to_owned()
        } else {
            tr("Pin session", "置顶会话").to_owned()
        },
        archive_label: i18n::archive().to_owned(),
        delete_label: i18n::delete().to_owned(),
        disabled: chat.pending.get(),
    }
}

/// The conversation header's state and commands.
#[module]
pub struct Header;

#[module]
impl Header {
    /// The live header state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<HeaderState> {
        let chat = chat();
        computed(move || header_state(chat))
    }

    /// The sheet menu's open state changed natively.
    pub fn set_menu_open(open: bool, _cx: &mut ModuleCx) {
        chat().header_menu_open.set(open);
    }

    /// Rename the current session.
    pub fn rename(_cx: &mut ModuleCx) {
        chat().rename();
    }

    /// Toggle the current session's pinned state.
    pub fn pin(_cx: &mut ModuleCx) {
        chat().pin_session();
    }

    /// Archive the current session.
    pub fn archive(_cx: &mut ModuleCx) {
        chat().archive_session();
    }

    /// Delete the current session.
    pub fn delete(_cx: &mut ModuleCx) {
        chat().delete_session();
    }
}

pub(crate) fn register(registry: &mut Registry) {
    registry.module::<Header>();
}
