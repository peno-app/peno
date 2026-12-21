use native_agent_protocol::envelope::{RelayRequest, RelayResponse};
use serde_json::Value;

#[test]
fn relay_v1_round_trips() {
    for line in include_str!("../../fixtures/relay-v1.jsonl").lines() {
        let expected: Value = serde_json::from_str(line).unwrap();
        let (to_relay, from_relay) = match expected["type"].as_str().unwrap() {
            "hello" | "pair_register" | "pair_claim" | "pair_list" | "pair_confirm" | "splice"
            | "unpair" | "device_revoke" | "push_register" | "push_request" => (true, false),
            "pair_handshake" | "data" => (true, true),
            _ => (false, true),
        };
        let request = serde_json::from_str::<RelayRequest>(line);
        let response = serde_json::from_str::<RelayResponse>(line);
        assert_eq!(request.is_ok(), to_relay, "{line}");
        assert_eq!(response.is_ok(), from_relay, "{line}");
        if let Ok(frame) = request {
            assert_eq!(serde_json::to_value(frame).unwrap(), expected);
        }
        if let Ok(frame) = response {
            assert_eq!(serde_json::to_value(frame).unwrap(), expected);
        }
    }
}

#[test]
fn requests_reject_invalid_envelopes_and_mixed_fields() {
    for line in [
        r#"{"v":2,"type":"pair_list"}"#,
        r#"{"type":"pair_list"}"#,
        r#"{"v":1,"v":1,"type":"pair_list"}"#,
        r#"{"v":1,"type":"pair_list","type":"pair_list"}"#,
        r#"{"v":1,"type":"pair_list","extra":true}"#,
        r#"{"v":1,"type":"splice","pairing_id":"a","pairing_id":"b"}"#,
        r#"{"v":1,"type":"hello","device_id":"a","token":"b","role":"host"}"#,
        r#"{"v":1,"type":"pair_handshake","pairing_id":"a","payload":"YQ","droppable":true}"#,
        r#"{"v":1,"type":"data","pairing_id":"a","payload":"YQ","droppable":null}"#,
    ] {
        assert!(
            serde_json::from_str::<RelayRequest>(line).is_err(),
            "{line}"
        );
    }
}

#[test]
fn only_pending_pairings_have_expiry() {
    for line in [
        r#"{"v":1,"type":"pair_status","pairing_id":"a","peer_id":"b","public_key":"key","state":"active","confirmed":true,"expires_at":42}"#,
        r#"{"v":1,"type":"pair_status","pairing_id":"a","peer_id":"b","public_key":"key","state":"pending","confirmed":false}"#,
    ] {
        assert!(
            serde_json::from_str::<RelayResponse>(line).is_err(),
            "{line}"
        );
    }
}
