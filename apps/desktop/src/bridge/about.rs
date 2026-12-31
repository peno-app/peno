//! About tab state and software update commands.

use nsh_core::element::computed;
use nsh_core::prelude::*;

use super::store;
use crate::state::{InstallAccess, Store, UpdatePhase};

/// What the About tab shows.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct AboutState {
    /// Installed version, when known.
    pub version: Option<String>,
    /// Installed build number, when known.
    pub build: Option<f64>,
    /// `unsupported`, `idle`, `checking`, `upToDate`, `available`,
    /// `downloading`, `installing`, `restarting` or `failed`.
    pub phase: String,
    /// Download progress from 0 to 100, when the size is known.
    pub percent: Option<f64>,
    /// Why the update failed.
    pub error: Option<String>,
    /// The version on offer.
    pub update_version: Option<String>,
    /// Release notes in Markdown, when they say anything.
    pub notes: Option<String>,
    /// Sessions are running, so an update must wait.
    pub busy_sessions: bool,
    /// `writable`, `translocated` or `readOnly`.
    pub install_access: String,
    /// The installed app, when it cannot be replaced.
    pub app_path: Option<String>,
    /// The directory that cannot be written.
    pub blocked_directory: Option<String>,
    /// Where to download the update by hand.
    pub download_url: Option<String>,
}

fn phase_name(phase: &UpdatePhase) -> &'static str {
    match phase {
        UpdatePhase::Unsupported => "unsupported",
        UpdatePhase::Idle => "idle",
        UpdatePhase::Checking => "checking",
        UpdatePhase::UpToDate => "upToDate",
        UpdatePhase::Available => "available",
        UpdatePhase::Downloading { .. } => "downloading",
        UpdatePhase::Installing => "installing",
        UpdatePhase::Restarting => "restarting",
        UpdatePhase::Failed(_) => "failed",
    }
}

fn progress_percent(phase: &UpdatePhase) -> Option<f64> {
    match phase {
        UpdatePhase::Downloading {
            received,
            total: Some(total),
        } if *total > 0 => Some((*received as f64 / *total as f64 * 100.0).min(100.0)),
        _ => None,
    }
}

fn about_state(store: Store, version: &Option<String>, build: Option<u64>) -> AboutState {
    let phase = store.update_phase_signal().get();
    let info = store.update_info_signal().get();
    let (install_access, app_path, blocked_directory) = match store.update_access() {
        InstallAccess::Writable => ("writable", None, None),
        InstallAccess::Translocated { app } => ("translocated", Some(app), None),
        InstallAccess::ReadOnly { app, directory } => ("readOnly", Some(app), Some(directory)),
    };
    AboutState {
        version: version.clone(),
        build: build.map(|build| build as f64),
        phase: phase_name(&phase).to_owned(),
        percent: progress_percent(&phase),
        error: match &phase {
            UpdatePhase::Failed(error) => Some(error.clone()),
            _ => None,
        },
        update_version: info.as_ref().map(|info| info.version.clone()),
        notes: info
            .and_then(|info| info.notes)
            .filter(|notes| !notes.trim().is_empty()),
        busy_sessions: store.has_running_sessions(),
        install_access: install_access.to_owned(),
        app_path: app_path.map(|path| path.display().to_string()),
        blocked_directory: blocked_directory.map(|path| path.display().to_string()),
        download_url: store.update_download_url(),
    }
}

/// About tab state and software update commands.
#[module]
pub struct About;

#[module]
impl About {
    /// The About tab's live state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<AboutState> {
        let store = store();
        let (version, build) = crate::update::app_version(store.current_version());
        computed(move || about_state(store, &version, build))
    }

    /// Asks for a newer release.
    pub fn check_for_updates(_cx: &mut ModuleCx) {
        store().check_for_updates();
    }

    /// Installs the offered release and restarts.
    pub fn install_update(_cx: &mut ModuleCx) {
        store().install_update();
    }
}
