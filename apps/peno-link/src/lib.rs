//! Link v2 shared library: identity, invitations, pairing policy, session context,
//! transport codecs and relay connectivity. `protocol/frames.md` is the wire contract.

pub mod discovery;
pub mod endpoint;
pub mod identity;
pub mod invite;
pub mod pairing;
pub mod session;
pub mod transport;

pub use endpoint::{
    DIRECT_PATH, DIRECT_PORT, LOCAL_URL, OFFICIAL_URL, RELAY_PATH, default_relay_url,
    local_direct_urls, normalize_direct, normalize_relay,
};
pub use identity::{Identity, IdentityError, KEY_BYTES};
pub use invite::{Invite, InviteError};
pub use peno_protocol::{app, link};
pub use session::{
    Credentials, DirectResponder, Failure, Host, Offer, Phone, SharedRelay, connect_host_relay,
    direct_server_handshake, ensure_phone_relay_token, ensure_relay_token, host_pair_relay_shared,
    host_push_shared, host_resume_shared, phone_pair, phone_resume, phone_resume_direct,
    phone_resume_with_hint, unpair,
};

pub fn default_url() -> String {
    default_relay_url()
}
