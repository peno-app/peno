//! Main window layout state and commands.

use nsh_core::element::computed;
use nsh_core::element::desktop::current_window;
use nsh_core::prelude::*;

use super::store;
use crate::state::{MainPane, Store};
use crate::ui::Directory;

/// Installs the app menu and window-wide hooks for the lifetime of the store.
pub(crate) fn install_hooks(store: Store) {
    crate::ui::menu::install(store, crate::ui::rail_directory(store));
    #[cfg(target_os = "macos")]
    {
        let settings_open = store.settings_open_signal();
        let owner = Owner::current();
        effect(move || {
            let open = settings_open.get();
            owner.run(|| {
                spawn(async move {
                    let _ = run_on_main_thread(move || {
                        if open {
                            crate::macos_window_drag::install_for_settings_window();
                        } else {
                            crate::macos_window_drag::cleanup();
                        }
                    })
                    .await;
                });
            });
        });
    }
    current_window().on_focus_change(move |focused| {
        if !focused {
            store.clear_folder_drop_preview();
        }
        store.on_window_focus(focused);
    });
    effect(move || {
        let blocked = store.image_preview_signal().get().is_some()
            || store.rename_target().get().is_some()
            || store.workspace_settings_signal().get().is_some()
            || store.bot_settings_signal().get().is_some()
            || store.main_pane_signal().get() != MainPane::Chat;
        if blocked {
            drop(set_timeout(std::time::Duration::ZERO, move || {
                store.clear_folder_drop_preview();
            }));
        }
    });
}

/// What the main window layout shows.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ShellState {
    /// `chat`, `bots` (no bot conversation open), `usage`, `schedule` or `remote`.
    pub page: String,
    /// The background service's last error.
    pub daemon_error: Option<String>,
    /// The highlighted rail entry: `sessions`, `schedule`, `bots`, `usage`,
    /// `remote` or `settings`.
    pub destination: String,
    /// The directory pane beside the rail is hidden.
    pub folded: bool,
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
        let directory = crate::ui::rail_directory(store);
        let folded = crate::ui::directory_folded(store);
        computed(move || ShellState {
            destination: if store.settings_open_signal().get() {
                "settings"
            } else {
                match directory.get() {
                    Some(Directory::Sessions) => "sessions",
                    Some(Directory::Schedule) => "schedule",
                    Some(Directory::Bots) => "bots",
                    Some(Directory::Usage) => "usage",
                    None => "remote",
                }
            }
            .to_owned(),
            folded: folded.get(),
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

    /// Opens a rail entry. A hidden directory pane comes back; Usage pressed
    /// again returns to the previous page.
    pub fn navigate(destination: String, _cx: &mut ModuleCx) {
        let store = store();
        let folded = crate::ui::directory_folded(store);
        let page = match destination.as_str() {
            "remote" => return store.main_pane_signal().set(MainPane::Remote),
            "settings" => return store.toggle_settings(),
            page => page,
        };
        let hidden = folded.get_untracked();
        folded.set(false);
        match page {
            "sessions" => store.open_sessions(),
            "schedule" => store.open_automations(),
            "bots" => store.open_bots(),
            "usage" if hidden => store.open_usage(),
            "usage" => store.toggle_usage(),
            _ => {}
        }
    }

    /// Restarts the app to replace an unusable background service.
    pub fn restart(_cx: &mut ModuleCx) {
        store().restart_desktop();
    }

    /// Bumps once per daemon snapshot so TSX commits even when only
    /// non-visual session state changed.
    pub fn revision(_cx: &mut ModuleCx) -> Memo<u64> {
        let revision = store().revision_signal();
        computed(move || revision.get())
    }
}
