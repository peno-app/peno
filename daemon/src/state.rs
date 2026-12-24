//! Persistent daemon state: the saved host pairing lives here, not in the UI state.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use peno_relay_probe::sessions::Credentials;
use serde::{Deserialize, Serialize};

pub const STATE_FILE: &str = "state.json";
pub const ENDPOINT_FILE: &str = "endpoint.json";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedLink {
    pub workspace: String,
    pub workspace_name: String,
    pub credentials: Credentials,
}

#[derive(Default, Serialize, Deserialize)]
struct StateFile {
    #[serde(default)]
    link: Option<SavedLink>,
}

pub fn state_path(dir: &Path) -> PathBuf {
    dir.join(STATE_FILE)
}

pub fn load_saved_link(dir: &Path) -> Option<SavedLink> {
    let text = fs::read_to_string(state_path(dir)).ok()?;
    serde_json::from_str::<StateFile>(&text).ok()?.link
}

pub fn has_saved_link(dir: &Path) -> bool {
    load_saved_link(dir).is_some()
}

pub fn save_saved_link(dir: &Path, link: Option<&SavedLink>) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let state = StateFile {
        link: link.cloned(),
    };
    let text = serde_json::to_string_pretty(&state)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let target = state_path(dir);
    let temp = dir.join("state.json.tmp");
    fs::write(&temp, text)?;
    set_private(&temp)?;
    fs::rename(&temp, &target)?;
    Ok(())
}

pub fn set_private(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}
