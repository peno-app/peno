//! Persistent daemon Link v2 state: one host identity and the pairing registry.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use peno_link::{Credentials, Identity};
use serde::{Deserialize, Serialize};

pub const IDENTITY_FILE: &str = "identity.json";
pub const LINKS_FILE: &str = "links.json";
pub const ENDPOINT_FILE: &str = "endpoint.json";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct HostIdentityState {
    pub identity: Identity,
    #[serde(default)]
    pub relay_tokens: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LinkRecord {
    pub link_id: u64,
    pub credentials: Credentials,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_name: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
struct LinksFile {
    #[serde(default)]
    links: Vec<LinkRecord>,
}

pub fn identity_path(dir: &Path) -> PathBuf {
    dir.join(IDENTITY_FILE)
}

pub fn links_path(dir: &Path) -> PathBuf {
    dir.join(LINKS_FILE)
}

pub fn load_identity(dir: &Path) -> io::Result<HostIdentityState> {
    if let Ok(text) = fs::read_to_string(identity_path(dir))
        && let Ok(state) = serde_json::from_str::<HostIdentityState>(&text)
        && state.identity.validate().is_ok()
    {
        return Ok(state);
    }
    let identity = Identity::generate()
        .map_err(|_| io::Error::other("cannot generate host Link v2 identity"))?;
    let state = HostIdentityState {
        identity,
        relay_tokens: BTreeMap::new(),
    };
    save_identity(dir, &state)?;
    Ok(state)
}

pub fn save_identity(dir: &Path, state: &HostIdentityState) -> io::Result<()> {
    write_private(dir, identity_path(dir), "identity.json.tmp", state)
}

pub fn load_links(dir: &Path) -> Vec<LinkRecord> {
    let Ok(text) = fs::read_to_string(links_path(dir)) else {
        return Vec::new();
    };
    serde_json::from_str::<LinksFile>(&text)
        .map(|file| file.links)
        .unwrap_or_default()
}

pub fn save_links(dir: &Path, links: &[LinkRecord]) -> io::Result<()> {
    let file = LinksFile {
        links: links.to_vec(),
    };
    write_private(dir, links_path(dir), "links.json.tmp", &file)
}

pub fn has_saved_link(dir: &Path) -> bool {
    !load_links(dir).is_empty()
}

fn write_private<T: Serialize>(
    dir: &Path,
    target: PathBuf,
    temp_name: &str,
    value: &T,
) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let text = serde_json::to_string_pretty(value)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let temp = dir.join(temp_name);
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
