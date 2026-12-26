//! `peno://pair?v=2` invitation parsing and encoding.

pub use peno_protocol::link::{Invite, InviteError, MAX_DIRECT_ENDPOINTS, OFFER_TTL_SECONDS};

pub fn parse(raw: &str) -> Result<Invite, InviteError> {
    Invite::parse(raw)
}

pub fn encode(invite: &Invite) -> Result<String, InviteError> {
    invite.to_url()
}

pub fn is_invitation(raw: &str) -> bool {
    Invite::parse(raw).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = "peno://pair?v=2&host=host_01&key=AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8&pairing=pair_01&code=cde0123456789abcdef0123456789ab&secret=ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8&relay=wss%3A%2F%2Frelay.example.com%2Fv2%2Fws";

    #[test]
    fn wraps_the_shared_v2_codec() {
        let invite = parse(VALID).unwrap();
        assert!(is_invitation(VALID));
        assert_eq!(encode(&invite).unwrap(), VALID);
    }

    #[test]
    fn rejects_legacy_tickets_and_versions() {
        for legacy in [
            "chat1:host_01:key:code:secret",
            "test1:key:code",
            "peno://pair?v=1&relay=wss://relay.example.com/v2/ws&ticket=x",
        ] {
            assert!(!is_invitation(legacy), "accepted {legacy}");
        }
    }

    #[test]
    fn invite_url_with_relay_and_direct_endpoints_exceeds_256_chars() {
        let invite = Invite {
            host: "tUpQH_TzfbDQiKiqIMJ85w".into(),
            key: "JpJS-J1K8XFmwbU4cHsRk04Ag8ZLshYyWb8NnG9-uC4".into(),
            pairing: "Oia5t3vc5Gfjr6IucvXMnA".into(),
            code: "cde0123456789abcdef0123456789ab".into(),
            secret: "zCw_tdsDJGysYixiRVv16xs3R5qvgxAO5kVCe6QPVWs".into(),
            relay: Some("wss://relay.peno.app/v2/ws".into()),
            direct: (1..=4)
                .map(|i| format!("ws://192.168.0.{i}:6769/v2/link"))
                .collect(),
        };
        let encoded = encode(&invite).unwrap();
        assert!(
            encoded.len() > 256,
            "invitation unexpectedly short: {encoded}"
        );
        assert_eq!(parse(&encoded).unwrap(), invite);
    }
}
