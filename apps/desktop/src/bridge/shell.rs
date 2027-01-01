//! Main window layout state and commands.

use nsh_core::element::computed;
use nsh_core::prelude::*;

use super::store;
use crate::state::MainPane;

/// What the main window layout shows.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ShellState {
    /// `chat`, `bots` (no bot conversation open), `usage`, `schedule` or `remote`.
    pub page: String,
    /// The background service's last error.
    pub daemon_error: Option<String>,
    /// At least one bot exists.
    pub has_bots: bool,
}

/// Main window layout state and commands.
#[module]
pub struct MainShell;

#[module]
impl MainShell {
    /// The layout's live state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<ShellState> {
        let store = store();
        computed(move || ShellState {
            page: match store.main_pane_signal().get() {
                MainPane::Chat if store.bots_open() && store.active_session().is_none() => "bots",
                MainPane::Chat => "chat",
                MainPane::Usage => "usage",
                MainPane::Schedule => "schedule",
                MainPane::Remote => "remote",
            }
            .to_owned(),
            daemon_error: store.daemon_error_signal().get(),
            has_bots: !store.bots_signal().with(Vec::is_empty),
        })
    }

    /// Opens the editor for a new bot.
    pub fn new_bot(_cx: &mut ModuleCx) {
        store().open_new_bot();
    }

    /// Restarts the app to replace an unusable background service.
    pub fn restart(_cx: &mut ModuleCx) {
        store().restart_desktop();
    }
}
