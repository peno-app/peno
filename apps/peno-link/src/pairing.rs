//! Transport-agnostic pairing policy and confirmation state.

use std::fmt;

use peno_protocol::link::{OFFER_TTL_SECONDS, Role};

pub const MAX_FAILED_ATTEMPTS: u32 = 5;

/// Unix second at which a new offer expires.
pub fn offer_deadline(now_secs: i64) -> i64 {
    now_secs.saturating_add(OFFER_TTL_SECONDS as i64)
}

pub fn offer_expired(now_secs: i64, expires_at: i64) -> bool {
    now_secs >= expires_at
}

/// Whether another claim may be attempted for a code handle.
pub fn claim_allowed(failed_attempts: u32) -> bool {
    failed_attempts < MAX_FAILED_ATTEMPTS
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub expires_at: i64,
    pub host_confirmed: bool,
    pub phone_confirmed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairingState {
    Pending(Pending),
    Active,
    Revoked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairingError {
    Expired,
    Revoked,
}

impl fmt::Display for PairingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Expired => "pairing expired",
            Self::Revoked => "pairing revoked",
        })
    }
}

impl std::error::Error for PairingError {}

impl PairingState {
    pub fn pending(expires_at: i64) -> Self {
        Self::Pending(Pending {
            expires_at,
            host_confirmed: false,
            phone_confirmed: false,
        })
    }

    pub fn confirm(&mut self, role: Role, now_secs: i64) -> Result<(), PairingError> {
        match self {
            Self::Pending(pending) if offer_expired(now_secs, pending.expires_at) => {
                *self = Self::Revoked;
                Err(PairingError::Expired)
            }
            Self::Pending(pending) => {
                match role {
                    Role::Host => pending.host_confirmed = true,
                    Role::Mobile => pending.phone_confirmed = true,
                }
                if pending.host_confirmed && pending.phone_confirmed {
                    *self = Self::Active;
                }
                Ok(())
            }
            Self::Active => Ok(()),
            Self::Revoked => Err(PairingError::Revoked),
        }
    }

    pub fn expire(&mut self, now_secs: i64) -> bool {
        if let Self::Pending(pending) = self
            && offer_expired(now_secs, pending.expires_at)
        {
            *self = Self::Revoked;
            return true;
        }
        false
    }

    pub fn revoke(&mut self) {
        *self = Self::Revoked;
    }

    pub fn is_active(&self) -> bool {
        matches!(self, Self::Active)
    }

    pub fn confirmed(&self, role: Role) -> bool {
        match self {
            Self::Pending(pending) => match role {
                Role::Host => pending.host_confirmed,
                Role::Mobile => pending.phone_confirmed,
            },
            Self::Active => true,
            Self::Revoked => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offer_deadline_and_attempt_limit_are_fixed_policy() {
        assert_eq!(offer_deadline(1_000), 1_300);
        assert_eq!(offer_deadline(i64::MAX), i64::MAX);
        assert!(!offer_expired(1_299, 1_300));
        assert!(offer_expired(1_300, 1_300));
        assert!(claim_allowed(0));
        assert!(claim_allowed(MAX_FAILED_ATTEMPTS - 1));
        assert!(!claim_allowed(MAX_FAILED_ATTEMPTS));
    }

    #[test]
    fn both_confirmations_activate_once() {
        let mut pairing = PairingState::pending(1_300);
        assert_eq!(pairing.confirm(Role::Host, 1_000), Ok(()));
        assert!(pairing.confirmed(Role::Host));
        assert!(!pairing.confirmed(Role::Mobile));
        assert!(!pairing.is_active());
        assert_eq!(pairing.confirm(Role::Host, 1_000), Ok(()));
        assert_eq!(pairing.confirm(Role::Mobile, 1_000), Ok(()));
        assert_eq!(pairing, PairingState::Active);
        assert_eq!(pairing.confirm(Role::Mobile, 2_000), Ok(()));
    }

    #[test]
    fn expiry_is_exclusive_and_revokes_pending_pairings() {
        let mut pairing = PairingState::pending(1_300);
        assert_eq!(
            pairing.confirm(Role::Host, 1_300),
            Err(PairingError::Expired)
        );
        assert_eq!(pairing, PairingState::Revoked);
        assert_eq!(
            pairing.confirm(Role::Mobile, 1_301),
            Err(PairingError::Revoked)
        );
        assert!(!pairing.expire(1_302));
    }

    #[test]
    fn expire_only_affects_expired_pending_pairings() {
        let mut pairing = PairingState::pending(1_300);
        assert!(!pairing.expire(1_299));
        assert!(pairing.expire(1_300));
        assert_eq!(pairing, PairingState::Revoked);

        let mut active = PairingState::pending(1_300);
        active.confirm(Role::Host, 1_000).unwrap();
        active.confirm(Role::Mobile, 1_000).unwrap();
        assert!(!active.expire(2_000));
        assert!(active.is_active());
    }

    #[test]
    fn revocation_is_terminal() {
        let mut pairing = PairingState::pending(1_300);
        pairing.revoke();
        assert_eq!(
            pairing.confirm(Role::Host, 1_000),
            Err(PairingError::Revoked)
        );
        assert!(!pairing.confirmed(Role::Host));
    }
}
