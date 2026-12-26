//! Link v2 wire contract: persistent identities, invitation links, relay control v2,
//! direct transport frames and the Noise session prologue.
//!
//! `protocol/frames.md` is the source of truth; this module mirrors it for Rust
//! consumers. Link v2 has no compatibility mode with the legacy relay v1 envelope.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Deserializer, Serialize, de};
use std::fmt;
use url::{Host, Url};

pub const VERSION: u16 = 2;
pub const MAX_FRAME_BYTES: usize = crate::app::MAX_FRAME_BYTES;
pub const MAX_DIRECT_ENDPOINTS: usize = 4;
pub const OFFER_TTL_SECONDS: u64 = 300;
pub const READY: &[u8] = b"peno-link-v2:ready";
pub const REJECT: &[u8] = b"peno-link-v2:reject";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    Relay,
    Direct,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Host,
    Mobile,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DirectMode {
    Pair,
    Resume,
}

/// UTF-8 LF-separated Noise prologue binding the handshake to one transport and pairing.
pub fn prologue(transport: Transport, host: &str, phone: &str, pairing: &str) -> String {
    format!(
        "peno-link-v2\n{}\n{host}\n{phone}\n{pairing}",
        match transport {
            Transport::Relay => "relay",
            Transport::Direct => "direct",
        }
    )
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope<T> {
    #[serde(deserialize_with = "link_version")]
    v: u16,
    #[serde(flatten)]
    pub frame: T,
}

impl<T> Envelope<T> {
    pub fn new(frame: T) -> Self {
        Self { v: VERSION, frame }
    }
}

fn link_version<'de, D: Deserializer<'de>>(de: D) -> Result<u16, D::Error> {
    match u16::deserialize(de)? {
        VERSION => Ok(VERSION),
        _ => Err(de::Error::custom("unsupported link version")),
    }
}

// Optional fields may be absent, but a present value cannot be null.
fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(de: D) -> Result<Option<T>, D::Error> {
    T::deserialize(de).map(Some)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Hello {
    Register {
        role: Role,
        device_id: String,
        public_key: String,
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        name: Option<String>,
    },
    Reconnect {
        device_id: String,
        token: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairHandshake {
    pub pairing_id: String,
    pub payload: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Data {
    pub pairing_id: String,
    pub payload: String,
    /// Legacy wire hint retained for decoding compatibility. `data` payloads are
    /// Noise transport ciphertext and are never droppable: senders omit this field
    /// and receivers must decrypt frames marked `Some(true)` in stream order.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub droppable: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pairing {
    pub pairing_id: String,
    pub peer_id: String,
    pub public_key: String,
    /// Whether the receiving endpoint has confirmed.
    pub confirmed: bool,
    #[serde(flatten)]
    pub state: PairState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum PairState {
    Pending {
        /// Unix seconds.
        expires_at: i64,
    },
    Active {},
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    UnsupportedVersion,
    BadFrame,
    Unauthorized,
    Forbidden,
    InvalidCode,
    InvalidPairing,
    DeviceConflict,
    PeerOffline,
    RateLimited,
    PushUnavailable,
    Internal,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Hello(Hello),
    OfferRegister {
        pairing_id: String,
        code: String,
        /// Unix seconds.
        expires_at: i64,
    },
    PairClaim {
        code: String,
    },
    PairHandshake(PairHandshake),
    PairConfirm {
        pairing_id: String,
    },
    PairList {},
    Splice {
        pairing_id: String,
    },
    Data(Data),
    Unpair {
        pairing_id: String,
    },
    DeviceRevoke {},
    PushRegister {
        push_token: String,
    },
    PushRequest {
        pairing_id: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Response {
    Welcome {
        device_id: String,
        role: Role,
        push: bool,
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        token: Option<String>,
    },
    OfferRegistered {
        pairing_id: String,
        /// Unix seconds.
        expires_at: i64,
    },
    PairStatus(Pairing),
    Pairs {
        pairs: Vec<Pairing>,
    },
    PairHandshake(PairHandshake),
    SpliceStatus {
        pairing_id: String,
        online: bool,
    },
    Data(Data),
    Unpaired {
        pairing_id: String,
    },
    PushRegistered {},
    PushResult {
        pairing_id: String,
        sent: bool,
    },
    Error {
        error: ErrorCode,
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        pairing_id: Option<String>,
    },
}

pub type RelayRequest = Envelope<Request>;
pub type RelayResponse = Envelope<Response>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum DirectClientFrame {
    Hello {
        host_id: String,
        pairing_id: String,
        mode: DirectMode,
    },
    PairClaim {
        code: String,
        phone_id: String,
        public_key: String,
    },
    Handshake {
        payload: String,
    },
    Data {
        payload: String,
    },
    Error {
        error: ErrorCode,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum DirectHostFrame {
    Hello {
        host_id: String,
        pairing_id: String,
        mode: DirectMode,
    },
    Handshake {
        payload: String,
    },
    Data {
        payload: String,
    },
    Error {
        error: ErrorCode,
    },
}

pub type DirectRequest = Envelope<DirectClientFrame>;
pub type DirectResponse = Envelope<DirectHostFrame>;

fn valid_key(value: &str) -> bool {
    decode_key(value).is_some()
}

/// Parsed `peno://pair?v=2` invitation. The URL is secret because it carries the code and PSK.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invite {
    pub host: String,
    pub key: String,
    pub pairing: String,
    pub code: String,
    pub secret: String,
    pub relay: Option<String>,
    pub direct: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InviteError {
    Malformed,
    Version,
    Address,
    Encoding,
    Size,
}

impl fmt::Display for InviteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Malformed => "malformed invitation",
            Self::Version => "unsupported invitation version",
            Self::Address => "invalid invitation address",
            Self::Encoding => "invalid invitation encoding",
            Self::Size => "too many invitation candidates",
        })
    }
}

impl std::error::Error for InviteError {}

impl Invite {
    /// Parse and validate a `peno://pair?v=2` invitation link.
    pub fn parse(raw: &str) -> Result<Self, InviteError> {
        let url = Url::parse(raw.trim()).map_err(|_| InviteError::Malformed)?;
        if url.scheme() != "peno"
            || url.host_str() != Some("pair")
            || !matches!(url.path(), "" | "/")
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
            || url.fragment().is_some()
        {
            return Err(InviteError::Malformed);
        }
        let mut version = None;
        let mut host = None;
        let mut key = None;
        let mut pairing = None;
        let mut code = None;
        let mut secret = None;
        let mut relay = None;
        let mut direct = Vec::new();
        for (name, value) in url.query_pairs() {
            if name == "v" {
                if version.is_some() {
                    return Err(InviteError::Malformed);
                }
                if value.as_ref() != "2" {
                    return Err(InviteError::Version);
                }
                version = Some(value.into_owned());
                continue;
            }
            let value = value.into_owned();
            match name.as_ref() {
                "host" if host.is_none() => host = Some(value),
                "key" if key.is_none() => key = Some(value),
                "pairing" if pairing.is_none() => pairing = Some(value),
                "code" if code.is_none() => code = Some(value),
                "secret" if secret.is_none() => secret = Some(value),
                "relay" if relay.is_none() => relay = Some(value),
                "direct" => {
                    if direct.len() >= MAX_DIRECT_ENDPOINTS {
                        return Err(InviteError::Size);
                    }
                    direct.push(value);
                }
                _ => return Err(InviteError::Malformed),
            }
        }
        let Some(version) = version else {
            return Err(InviteError::Malformed);
        };
        if version != "2" {
            return Err(InviteError::Version);
        }
        let host = host.ok_or(InviteError::Malformed)?;
        let key = key.ok_or(InviteError::Malformed)?;
        let pairing = pairing.ok_or(InviteError::Malformed)?;
        let code = code.ok_or(InviteError::Malformed)?;
        let secret = secret.ok_or(InviteError::Malformed)?;
        if !valid_id(&host) || !valid_id(&pairing) {
            return Err(InviteError::Encoding);
        }
        if !valid_key(&key) || !valid_key(&secret) {
            return Err(InviteError::Encoding);
        }
        if !valid_code(&code) {
            return Err(InviteError::Encoding);
        }
        let relay = relay.as_deref().map(relay_endpoint).transpose()?;
        let direct = direct
            .iter()
            .map(|value| direct_endpoint(value))
            .collect::<Result<Vec<_>, _>>()?;
        if relay.is_none() && direct.is_empty() {
            return Err(InviteError::Address);
        }
        Ok(Self {
            host,
            key,
            pairing,
            code,
            secret,
            relay,
            direct,
        })
    }

    /// Build the canonical invitation URL, validating every field.
    pub fn to_url(&self) -> Result<String, InviteError> {
        if !valid_id(&self.host) || !valid_id(&self.pairing) {
            return Err(InviteError::Encoding);
        }
        if !valid_key(&self.key) || !valid_key(&self.secret) {
            return Err(InviteError::Encoding);
        }
        if !valid_code(&self.code) {
            return Err(InviteError::Encoding);
        }
        let relay = self.relay.as_deref().map(relay_endpoint).transpose()?;
        let direct = self
            .direct
            .iter()
            .map(|value| direct_endpoint(value))
            .collect::<Result<Vec<_>, _>>()?;
        if direct.len() > MAX_DIRECT_ENDPOINTS {
            return Err(InviteError::Size);
        }
        if relay.is_none() && direct.is_empty() {
            return Err(InviteError::Address);
        }
        let mut url = Url::parse("peno://pair").map_err(|_| InviteError::Malformed)?;
        {
            let mut query = url.query_pairs_mut();
            query
                .append_pair("v", "2")
                .append_pair("host", &self.host)
                .append_pair("key", &self.key)
                .append_pair("pairing", &self.pairing)
                .append_pair("code", &self.code)
                .append_pair("secret", &self.secret);
            if let Some(relay) = &relay {
                query.append_pair("relay", relay);
            }
            for endpoint in &direct {
                query.append_pair("direct", endpoint);
            }
        }
        Ok(url.into())
    }
}

/// Device and pairing identifiers are 1–64 ASCII letters, digits, `-` or `_`.
pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}

/// One-time invitation codes are 16–64 characters from the same id alphabet.
pub fn valid_code(value: &str) -> bool {
    (16..=64).contains(&value.len())
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}

/// Decode a canonical 32-byte unpadded base64url key or PSK.
pub fn decode_key(value: &str) -> Option<[u8; 32]> {
    let bytes = URL_SAFE_NO_PAD.decode(value).ok()?;
    let key: [u8; 32] = bytes.try_into().ok()?;
    (URL_SAFE_NO_PAD.encode(key) == value).then_some(key)
}

/// Whether an address belongs to loopback, private, link-local, CGNAT or IPv6 ULA ranges.
pub fn is_private_address(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(ip) => private_ipv4(ip),
        std::net::IpAddr::V6(ip) => private_ipv6(ip),
    }
}

fn private_ipv4(ip: std::net::Ipv4Addr) -> bool {
    let octets = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || (octets[0] == 100 && (64..=127).contains(&octets[1]))
}

fn private_ipv6(ip: std::net::Ipv6Addr) -> bool {
    let octets = ip.octets();
    ip.is_loopback()
        || (octets[0] & 0xfe) == 0xfc
        || (octets[0] == 0xfe && (octets[1] & 0xc0) == 0x80)
}

/// Validate and normalize a relay endpoint to its `/v2/ws` path.
pub fn relay_endpoint(input: &str) -> Result<String, InviteError> {
    let mut url = Url::parse(input.trim()).map_err(|_| InviteError::Address)?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(url.path(), "" | "/" | "/v2/ws")
        || url.port() == Some(0)
    {
        return Err(InviteError::Address);
    }
    let local = match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback() || ip.octets() == [10, 0, 2, 2],
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
        None => return Err(InviteError::Address),
    };
    if !(url.scheme() == "wss" || (local && url.scheme() == "ws")) {
        return Err(InviteError::Address);
    }
    url.set_path("/v2/ws");
    Ok(url.into())
}

/// Validate and normalize a private-network direct endpoint to its `/v2/link` path.
pub fn direct_endpoint(input: &str) -> Result<String, InviteError> {
    let mut url = Url::parse(input.trim()).map_err(|_| InviteError::Address)?;
    if url.scheme() != "ws"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(url.path(), "" | "/" | "/v2/link")
        || url.port() == Some(0)
    {
        return Err(InviteError::Address);
    }
    let local = match url.host() {
        Some(Host::Ipv4(ip)) => private_ipv4(ip),
        Some(Host::Ipv6(ip)) => private_ipv6(ip),
        Some(Host::Domain(name)) => {
            name == "localhost" || (name.ends_with(".local") && name.len() > ".local".len())
        }
        None => false,
    };
    if !local {
        return Err(InviteError::Address);
    }
    url.set_path("/v2/link");
    Ok(url.into())
}
