use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const KEY: &str = "link_v2";
#[cfg(target_os = "ios")]
const ACCOUNT: &str = "desktop_keychain_account";
#[cfg(target_os = "ios")]
const SERVICE: &str = "app.peno.mobile.pairings";

#[derive(Clone, PartialEq, Default, Serialize, Deserialize)]
pub(super) struct Devices {
    #[serde(default)]
    identity: Option<probe::Identity>,
    #[serde(default)]
    relay_tokens: BTreeMap<String, String>,
    pub(in crate::chat) entries: Vec<Device>,
    pub(in crate::chat) active: Option<u64>,
    serial: u64,
    #[serde(skip)]
    pub(super) locked: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Device {
    pub(in crate::chat) id: u64,
    #[serde(default)]
    alias: String,
    #[serde(default)]
    host_name: String,
    pub(in crate::chat) credentials: Credentials,
}

use crate::ui::{self, icon_control};
#[cfg(test)]
use crate::ui::{ActionStyle, action_button, row_control};
#[cfg(test)]
const ICON_BELL: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9"/><path d="M10.3 21a1.94 1.94 0 0 0 3.4 0"/></svg>"#;
#[cfg(test)]
const ICON_UPDATE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 1 1-2.64-6.36"/><path d="M21 3v6h-6"/><path d="M12 8v8m-3-3 3 3 3-3"/></svg>"#;

impl Device {
    pub(in crate::chat) fn label(&self) -> String {
        let alias = self.alias.trim();
        if !alias.is_empty() {
            return alias.to_owned();
        }
        let host_name = self.host_name.trim();
        if !host_name.is_empty() {
            return host_name.to_owned();
        }
        i18n::default_desktop_name(self.id)
    }
}

pub(super) enum Target {
    Desktop(u64),
    // The old connection must finish before a newly paired link takes over its cancel handle.
    Paired(Box<(probe::Phone, Credentials)>),
}

impl Devices {
    pub(super) fn load() -> Self {
        let locked = || Self {
            locked: true,
            ..Self::default()
        };
        #[cfg(target_os = "ios")]
        if let Some(account) = Storage::get_item(ACCOUNT) {
            let mut devices =
                security_framework::passwords::get_generic_password(SERVICE, &account)
                    .ok()
                    .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                    .unwrap_or_else(locked);
            if !devices.locked && devices.ensure_identity() {
                let _ = devices.save();
            }
            return devices;
        }
        if let Some(text) = Storage::get_item(KEY) {
            let mut devices: Self = serde_json::from_str(&text).unwrap_or_else(|_| locked());
            if !devices.locked && devices.ensure_identity() && !devices.save() {
                return locked();
            }
            #[cfg(target_os = "ios")]
            if !devices.locked && devices.save() {
                Storage::remove_item(KEY);
            }
            return devices;
        }
        let mut devices = Self::default();
        devices.ensure_identity();
        let _ = devices.save();
        devices
    }

    fn ensure_identity(&mut self) -> bool {
        if self.locked || self.identity.is_some() {
            return false;
        }
        match probe::Identity::generate() {
            Ok(identity) => {
                self.identity = Some(identity);
                true
            }
            Err(_) => {
                self.locked = true;
                false
            }
        }
    }

    pub(super) fn phone_identity(&self) -> Option<probe::Identity> {
        self.identity.clone()
    }

    pub(super) fn relay_token(&self, relay: &str) -> Option<String> {
        if relay.is_empty() {
            return None;
        }
        self.relay_tokens.get(relay).cloned().or_else(|| {
            self.entries
                .iter()
                .find(|entry| entry.credentials.url == relay)
                .map(|entry| entry.credentials.token.clone())
        })
    }

    #[cfg(not(target_os = "ios"))]
    fn save(&self) -> bool {
        !self.locked
            && serde_json::to_string(self).is_ok_and(|text| Storage::set_item(KEY, text).is_ok())
    }

    #[cfg(target_os = "ios")]
    fn save(&self) -> bool {
        use security_framework::{
            access_control::{ProtectionMode, SecAccessControl},
            passwords,
        };
        if self.locked {
            return false;
        }
        let Ok(bytes) = serde_json::to_vec(self) else {
            return false;
        };
        if let Some(account) = Storage::get_item(ACCOUNT) {
            return passwords::set_generic_password(SERVICE, &account, &bytes).is_ok();
        }
        // A reinstall must not silently pick up a previous installation's pairing.
        let mut random = [0; 16];
        if getrandom::fill(&mut random).is_err() {
            return false;
        }
        let account: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let mut options = passwords::PasswordOptions::new_generic_password(SERVICE, &account);
        let Ok(access) = SecAccessControl::create_with_protection(
            Some(ProtectionMode::AccessibleAfterFirstUnlockThisDeviceOnly),
            0,
        ) else {
            return false;
        };
        options.set_access_control(access);
        if passwords::set_generic_password_options(&bytes, options).is_err() {
            return false;
        }
        if Storage::set_item(ACCOUNT, account.clone()).is_err() {
            let _ = passwords::delete_generic_password(SERVICE, &account);
            return false;
        }
        Storage::remove_item(KEY);
        true
    }

    pub(super) fn adopt_identity_from_credentials(&mut self, credentials: &Credentials) {
        let candidate = probe::Identity {
            device_id: credentials.device_id.clone(),
            public_key: credentials.public_key.clone(),
            private_key: credentials.private_key.clone(),
        };
        if candidate.validate().is_ok() && self.identity.as_ref() != Some(&candidate) {
            self.identity = Some(candidate);
        }
    }

    fn add(&mut self, credentials: Credentials) {
        if !credentials.token.is_empty() {
            self.relay_tokens
                .insert(credentials.url.clone(), credentials.token.clone());
        }
        if let Some(existing) = self.entries.iter_mut().find(|entry| {
            entry.credentials.url == credentials.url
                && entry.credentials.device_id == credentials.device_id
                && entry.credentials.pairing_id == credentials.pairing_id
                && entry.credentials.peer_id == credentials.peer_id
        }) {
            self.active = Some(existing.id);
            existing.credentials = credentials;
            return;
        }
        self.serial += 1;
        self.active = Some(self.serial);
        self.entries.push(Device {
            id: self.serial,
            alias: String::new(),
            host_name: String::new(),
            credentials,
        });
    }

    pub(super) fn set_active_host_name(&mut self, name: &str) -> bool {
        let host_name = crate::device_name::sanitize_device_name(name).unwrap_or_default();
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| Some(entry.id) == self.active)
        else {
            return false;
        };
        if entry.host_name == host_name {
            return false;
        }
        entry.host_name = host_name;
        true
    }

    pub(super) fn replace_credentials(&mut self, credentials: &Credentials) {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| Some(entry.id) == self.active)
        {
            entry.credentials = credentials.clone();
        }
    }

    pub(super) fn current(&self) -> Option<Credentials> {
        self.entries
            .iter()
            .find(|entry| Some(entry.id) == self.active)
            .map(|entry| entry.credentials.clone())
    }

    pub(super) fn draft_key(&self) -> Option<String> {
        self.active.map(|id| format!("desktop_drafts_v2:{id}"))
    }

    pub(super) fn cache_key(&self) -> Option<String> {
        let id = self.active?;
        let entry = self.entries.iter().find(|entry| entry.id == id)?;
        Some(format!(
            "{id}:{}:{}",
            entry.credentials.device_id, entry.credentials.peer_id
        ))
    }
}

mod actions;
mod page;
pub(in crate::chat) use page::{mobile_version, speech_language_sheet};

#[cfg(test)]
mod tests;
