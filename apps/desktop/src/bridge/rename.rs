//! Rename dialog state and commands for workspaces and sessions.

use nsh_core::element::computed;
use nsh_core::prelude::*;

use super::store;
use crate::state::{RenameTarget, Store, WorkspaceModel};
use crate::ui::sidebar::workspace_display_name;

/// What the rename dialog shows.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct RenameState {
    /// The dialog is open.
    pub open: bool,
    /// `workspace` or `session`.
    pub kind: String,
    /// The workspace being renamed or containing the session.
    pub workspace_id: u64,
    /// The session being renamed, for sessions.
    pub session_id: Option<u64>,
    /// Dialog heading.
    pub title: String,
    /// Field label.
    pub label: String,
    /// Current value used to seed the draft.
    pub initial: String,
}

fn closed_state() -> RenameState {
    RenameState {
        open: false,
        kind: "workspace".to_owned(),
        workspace_id: 0,
        session_id: None,
        title: String::new(),
        label: String::new(),
        initial: String::new(),
    }
}

fn open_state(store: Store, target: Option<RenameTarget>) -> RenameState {
    let Some(target) = target else {
        return closed_state();
    };
    let (workspace_id, session_id) = match target {
        RenameTarget::Workspace(id) => (id, None),
        RenameTarget::Session(id, session) => (id, Some(session)),
    };
    let Some(workspace) = store.workspaces_signal().with(|list| {
        list.iter()
            .copied()
            .find(|workspace| workspace.id == workspace_id)
    }) else {
        return closed_state();
    };
    if let Some(session_id) = session_id {
        let Some(entry) = workspace
            .sessions
            .with(|entries| entries.iter().copied().find(|entry| entry.id == session_id))
        else {
            return closed_state();
        };
        let title = entry.model.meta.with(|meta| meta.title.clone());
        RenameState {
            open: true,
            kind: "session".to_owned(),
            workspace_id,
            session_id: Some(session_id),
            title: crate::i18n::tr("Rename session", "重命名会话"),
            label: crate::i18n::tr("Session title", "会话标题"),
            initial: title,
        }
    } else {
        RenameState {
            open: true,
            kind: "workspace".to_owned(),
            workspace_id,
            session_id: None,
            title: crate::i18n::tr("Rename workspace", "重命名工作区"),
            label: crate::i18n::tr("Workspace name", "工作区名称"),
            initial: workspace_display_name(&workspace),
        }
    }
}

fn session_entry(workspace: &WorkspaceModel, session_id: u64) -> bool {
    workspace
        .sessions
        .with(|entries| entries.iter().any(|entry| entry.id == session_id))
}

/// Rename dialog state and commands.
#[module]
pub struct Rename;

#[module]
impl Rename {
    /// The dialog's live state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<RenameState> {
        let store = store();
        computed(move || open_state(store, store.rename_target().get()))
    }

    /// Closes the dialog without renaming.
    pub fn close(_cx: &mut ModuleCx) {
        store().rename_target().set(None);
    }

    /// Saves the new workspace or session name.
    pub fn save(workspace: u64, session: Option<u64>, name: String, _cx: &mut ModuleCx) {
        let store = store();
        let Some(model) = store.workspace_by_id(workspace) else {
            store.rename_target().set(None);
            return;
        };
        if let Some(session_id) = session {
            if name.trim().is_empty() || !session_entry(&model, session_id) {
                store.rename_target().set(None);
                return;
            }
            store.rename_session(model, session_id, name);
        } else {
            store.rename_workspace(model.id, Some(name));
        }
        store.rename_target().set(None);
    }
}
