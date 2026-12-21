//! Relay v1 control frames. Payloads are opaque; heartbeats use WebSocket ping/pong.

use serde::{Deserialize, Deserializer, Serialize, de};

use crate::PROTOCOL_VERSION;

pub type RelayRequest = Envelope<Request>;
pub type RelayResponse = Envelope<Response>;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope<T> {
    #[serde(deserialize_with = "control_version")]
    v: u16,
    #[serde(flatten)]
    pub frame: T,
}

impl<T> Envelope<T> {
    pub fn new(frame: T) -> Self {
        Self {
            v: PROTOCOL_VERSION,
            frame,
        }
    }
}

fn control_version<'de, D: Deserializer<'de>>(de: D) -> Result<u16, D::Error> {
    match u16::deserialize(de)? {
        PROTOCOL_VERSION => Ok(PROTOCOL_VERSION),
        _ => Err(de::Error::custom("unsupported relay version")),
    }
}

// Optional fields may be absent, but a present value cannot be null.
fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(de: D) -> Result<Option<T>, D::Error> {
    T::deserialize(de).map(Some)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Host,
    Mobile,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Hello {
    Register {
        role: Role,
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

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairHandshake {
    pub pairing_id: String,
    pub payload: String,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Data {
    pub pairing_id: String,
    pub payload: String,
    /// Omission means reliable delivery (false).
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub droppable: Option<bool>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Hello(Hello),
    // Empty struct variants, unlike unit variants, reject unexpected fields.
    PairRegister {},
    PairClaim { code: String },
    PairList {},
    PairHandshake(PairHandshake),
    PairConfirm { pairing_id: String },
    Splice { pairing_id: String },
    Data(Data),
    Unpair { pairing_id: String },
    DeviceRevoke {},
    PushRegister { push_token: String },
    PushRequest { pairing_id: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pairing {
    pub pairing_id: String,
    pub peer_id: String,
    pub public_key: String,
    pub confirmed: bool,
    #[serde(flatten)]
    pub state: PairState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum PairState {
    Pending { expires_at: i64 },
    Active {},
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    UnsupportedVersion,
    BadFrame,
    Unauthorized,
    Forbidden,
    InvalidCode,
    InvalidPairing,
    PeerOffline,
    RateLimited,
    PushUnavailable,
    Internal,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    PairCode {
        code: String,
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
