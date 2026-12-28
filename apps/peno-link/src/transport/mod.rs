//! Strict frame codecs and opaque payload encoding for both Link v2 transports.

pub mod direct;
pub mod relay;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

pub use peno_protocol::link::{ErrorCode, MAX_FRAME_BYTES, Transport};

pub(crate) fn failure_for_error(error: ErrorCode) -> crate::Failure {
    use crate::Failure;
    match error {
        ErrorCode::UnsupportedVersion | ErrorCode::BadFrame | ErrorCode::Internal => {
            Failure::Protocol
        }
        ErrorCode::Unauthorized
        | ErrorCode::Forbidden
        | ErrorCode::InvalidCode
        | ErrorCode::InvalidPairing => Failure::Invitation,
        ErrorCode::DeviceConflict | ErrorCode::PushUnavailable => Failure::Rejected,
        ErrorCode::PeerOffline => Failure::PeerOffline,
        ErrorCode::RateLimited => Failure::RateLimited,
    }
}

pub fn encode_payload(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Decode a nonempty, canonical unpadded base64url payload. `URL_SAFE_NO_PAD`
/// already enforces the alphabet, rejects padding and rejects non-zero trailing
/// bits, so no re-encode is needed on the hot frame path.
pub fn decode_payload(text: &str) -> Option<Vec<u8>> {
    let bytes = URL_SAFE_NO_PAD.decode(text).ok()?;
    (!bytes.is_empty()).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payloads_round_trip_only_in_canonical_form() {
        let encoded = encode_payload(b"test-handshake");
        assert_eq!(encoded, "dGVzdC1oYW5kc2hha2U");
        assert_eq!(decode_payload(&encoded).unwrap(), b"test-handshake");
        assert_eq!(decode_payload(""), None);
        assert_eq!(decode_payload("dGVzdC1oYW5kc2hha2U="), None);
        assert_eq!(decode_payload("not base64"), None);
        // Non-canonical trailing bits and padding must stay rejected without a re-encode.
        assert_eq!(decode_payload("AB"), None);
        assert_eq!(decode_payload("AA"), Some(vec![0]));
        assert_eq!(decode_payload("A"), None);
        assert_eq!(decode_payload("+/"), None);
    }
}
