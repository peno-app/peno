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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_device_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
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
    let path = identity_path(dir);
    match fs::read_to_string(&path) {
        Ok(text) => {
            if let Ok(state) = serde_json::from_str::<HostIdentityState>(&text)
                && state.identity.validate().is_ok()
            {
                return Ok(state);
            }
            log::warn!(
                "peno-daemon: corrupt {}; backing up before generating a new identity",
                path.display()
            );
            if let Err(error) = backup_corrupt_file(&path) {
                log::warn!("peno-daemon: cannot back up {}: {error}", path.display());
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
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
    write_private(identity_path(dir), state)
}

fn links_backup_path(dir: &Path) -> PathBuf {
    dir.join("links.json.bak")
}

fn read_links_file(path: &Path) -> Option<Vec<LinkRecord>> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str::<LinksFile>(&text)
        .ok()
        .map(|file| file.links)
}

pub fn load_links(dir: &Path) -> Vec<LinkRecord> {
    let path = links_path(dir);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) => {
            if error.kind() != io::ErrorKind::NotFound {
                log::warn!("peno-daemon: cannot read {}: {error}", path.display());
            }
            return read_links_file(&links_backup_path(dir)).unwrap_or_default();
        }
    };
    match serde_json::from_str::<LinksFile>(&text) {
        Ok(file) => file.links,
        Err(error) => {
            log::warn!("peno-daemon: corrupt {}: {error}", path.display());
            if let Err(backup_error) = backup_corrupt_file(&path) {
                log::warn!(
                    "peno-daemon: cannot back up corrupt {}: {backup_error}",
                    path.display()
                );
            }
            if let Some(recovered) = read_links_file(&links_backup_path(dir)) {
                if let Err(save_error) = save_links(dir, &recovered) {
                    log::warn!("peno-daemon: cannot restore links from backup: {save_error}");
                }
                return recovered;
            }
            Vec::new()
        }
    }
}

pub fn save_links(dir: &Path, links: &[LinkRecord]) -> io::Result<()> {
    let file = LinksFile {
        links: links.to_vec(),
    };
    write_private(links_path(dir), &file)?;
    if let Err(error) = write_private(links_backup_path(dir), &file) {
        log::warn!("peno-daemon: cannot update links.json.bak: {error}");
    }
    Ok(())
}

pub(crate) fn backup_corrupt_file(path: &Path) -> io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".corrupt");
    let backup = path.with_file_name(name);
    crate::private_file::write(&backup, &fs::read(path)?)?;
    fs::remove_file(path)
}

pub fn has_saved_link(dir: &Path) -> bool {
    !load_links(dir).is_empty()
}

fn write_private<T: Serialize>(target: PathBuf, value: &T) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    crate::private_file::write(&target, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_links_file_loads_without_alias() {
        let file = LinksFile {
            links: vec![LinkRecord {
                link_id: 1,
                credentials: Credentials {
                    url: "ws://127.0.0.1:1/v2/ws".into(),
                    device_id: "host_01".into(),
                    token: "token".into(),
                    private_key: "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8".into(),
                    public_key: "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8".into(),
                    pairing_id: "pair_01".into(),
                    peer_id: "mobile_01".into(),
                    peer_key: "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8".into(),
                    secret: "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8".into(),
                    direct: Vec::new(),
                    last_direct: None,
                },
                device_name: Some("Phone One".into()),
                custom_device_name: None,
                device_model: Some("iPhone".into()),
                os_name: Some("iOS".into()),
                os_version: Some("18.1".into()),
                alias: None,
            }],
        };
        let mut value = serde_json::to_value(&file).unwrap();
        let record = value["links"][0].as_object_mut().unwrap();
        record.remove("alias");
        record.remove("custom_device_name");
        record.remove("device_model");
        record.remove("os_name");
        record.remove("os_version");
        let loaded: LinksFile = serde_json::from_value(value).unwrap();
        assert_eq!(loaded.links.len(), 1);
        assert_eq!(loaded.links[0].device_name.as_deref(), Some("Phone One"));
        assert!(loaded.links[0].alias.is_none());
        assert!(loaded.links[0].custom_device_name.is_none());
        assert!(loaded.links[0].device_model.is_none());
        assert!(loaded.links[0].os_name.is_none());
        assert!(loaded.links[0].os_version.is_none());
    }

    #[test]
    fn corrupt_identity_is_backed_up_before_regenerating() {
        let dir = tempfile::tempdir().unwrap();
        let corrupt = "{not a valid identity";
        std::fs::write(identity_path(dir.path()), corrupt).unwrap();

        let state = load_identity(dir.path()).expect("fresh identity");
        assert!(state.identity.validate().is_ok());
        assert_eq!(
            std::fs::read_to_string(dir.path().join("identity.json.corrupt")).unwrap(),
            corrupt
        );
        let reloaded = load_identity(dir.path()).unwrap();
        assert_eq!(reloaded, state, "regenerated identity must itself persist");
    }

    #[test]
    fn corrupt_links_back_up_corrupt_and_recover_from_backup() {
        let dir = tempfile::tempdir().unwrap();
        let record = LinkRecord {
            link_id: 7,
            credentials: Credentials {
                url: "ws://127.0.0.1:1/v2/ws".into(),
                device_id: "host_01".into(),
                token: "token".into(),
                private_key: "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8".into(),
                public_key: "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8".into(),
                pairing_id: "pair_01".into(),
                peer_id: "mobile_01".into(),
                peer_key: "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8".into(),
                secret: "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8".into(),
                direct: Vec::new(),
                last_direct: None,
            },
            device_name: Some("Phone".into()),
            custom_device_name: None,
            device_model: None,
            os_name: None,
            os_version: None,
            alias: None,
        };
        save_links(dir.path(), std::slice::from_ref(&record)).unwrap();
        let corrupt = "{links corrupted";
        std::fs::write(links_path(dir.path()), corrupt).unwrap();

        let loaded = load_links(dir.path());
        assert_eq!(loaded, vec![record], "pairings must recover from backup");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("links.json.corrupt")).unwrap(),
            corrupt
        );
        assert_eq!(load_links(dir.path()), loaded);
    }
}
