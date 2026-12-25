//! Persistent host and phone identities.

use std::fmt;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use peno_protocol::link::{decode_key, valid_id};
use serde::{Deserialize, Serialize};
use snow::Builder;

use crate::session::NOISE_PARAMS;

pub const KEY_BYTES: usize = 32;

/// Persistent Link v2 identity stored in daemon state or device-only storage.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub device_id: String,
    pub public_key: String,
    pub private_key: String,
}

impl fmt::Debug for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Identity")
            .field("device_id", &self.device_id)
            .field("public_key", &self.public_key)
            .field("private_key", &"<redacted>")
            .finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdentityError {
    InvalidId,
    InvalidKey,
    Unavailable,
}

impl fmt::Display for IdentityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidId => "invalid device id",
            Self::InvalidKey => "invalid identity key",
            Self::Unavailable => "cannot generate identity",
        })
    }
}

impl std::error::Error for IdentityError {}

impl Identity {
    pub fn generate() -> Result<Self, IdentityError> {
        let builder = Builder::new(
            NOISE_PARAMS
                .parse()
                .map_err(|_| IdentityError::Unavailable)?,
        );
        let keys = builder
            .generate_keypair()
            .map_err(|_| IdentityError::Unavailable)?;
        let mut id = [0u8; 16];
        getrandom::fill(&mut id).map_err(|_| IdentityError::Unavailable)?;
        Ok(Self {
            device_id: URL_SAFE_NO_PAD.encode(id),
            public_key: URL_SAFE_NO_PAD.encode(keys.public),
            private_key: URL_SAFE_NO_PAD.encode(keys.private),
        })
    }

    pub fn validate(&self) -> Result<(), IdentityError> {
        if !valid_id(&self.device_id) {
            return Err(IdentityError::InvalidId);
        }
        if decode_key(&self.public_key).is_none() || decode_key(&self.private_key).is_none() {
            return Err(IdentityError::InvalidKey);
        }
        Ok(())
    }

    pub fn public_key_bytes(&self) -> Option<[u8; KEY_BYTES]> {
        decode_key(&self.public_key)
    }

    pub fn private_key_bytes(&self) -> Option<[u8; KEY_BYTES]> {
        decode_key(&self.private_key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PUBLIC: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
    const PRIVATE: &str = "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8";

    fn identity() -> Identity {
        Identity {
            device_id: "host_01".into(),
            public_key: PUBLIC.into(),
            private_key: PRIVATE.into(),
        }
    }

    #[test]
    fn validates_ids_and_canonical_keys() {
        let identity = identity();
        assert_eq!(identity.validate(), Ok(()));
        assert_eq!(identity.public_key_bytes().unwrap()[0], 0);
        assert_eq!(identity.private_key_bytes().unwrap()[0], 0x20);
    }

    #[test]
    fn rejects_bad_ids_and_keys() {
        let mut bad = identity();
        bad.device_id = "not a device".into();
        assert_eq!(bad.validate(), Err(IdentityError::InvalidId));
        let mut bad = identity();
        bad.public_key = "short".into();
        assert_eq!(bad.validate(), Err(IdentityError::InvalidKey));
        let mut bad = identity();
        bad.private_key = format!("{PRIVATE}=");
        assert_eq!(bad.validate(), Err(IdentityError::InvalidKey));
    }

    #[test]
    fn generates_persistent_identities() {
        let first = Identity::generate().unwrap();
        let second = Identity::generate().unwrap();
        assert_eq!(first.validate(), Ok(()));
        assert_eq!(second.validate(), Ok(()));
        assert_ne!(first.device_id, second.device_id);
        assert_ne!(first.public_key, second.public_key);
        assert_ne!(first.private_key, second.private_key);
    }

    #[test]
    fn serializes_privately_but_redacts_debug_output() {
        let identity = identity();
        let json = serde_json::to_string(&identity).unwrap();
        assert_eq!(serde_json::from_str::<Identity>(&json).unwrap(), identity);
        let debug = format!("{identity:?}");
        assert!(debug.contains("<redacted>"));
        assert!(!debug.contains(PRIVATE));
    }
}
