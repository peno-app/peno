use peno_protocol::link::{
    DirectRequest, DirectResponse, ErrorCode, Invite, InviteError, RelayRequest, RelayResponse,
    Transport, VERSION, prologue,
};
use serde_json::Value;

fn fixture_lines(raw: &str) -> impl Iterator<Item = Value> + '_ {
    raw.lines()
        .map(|line| serde_json::from_str(line).expect("fixture line is JSON"))
}

#[test]
fn relay_v2_round_trips() {
    for expected in fixture_lines(include_str!("../../fixtures/relay-v2.jsonl")) {
        let line = expected.to_string();
        let (to_relay, from_relay) = match expected["type"].as_str().unwrap() {
            "pair_handshake" | "data" => (true, true),
            "hello" | "offer_register" | "pair_claim" | "pair_confirm" | "pair_list" | "splice"
            | "unpair" | "device_revoke" | "push_register" | "push_request" => (true, false),
            "welcome" | "offer_registered" | "pair_status" | "pairs" | "splice_status"
            | "unpaired" | "push_registered" | "push_result" | "error" => (false, true),
            other => panic!("unexpected relay frame type {other}"),
        };
        let parsed = serde_json::from_str::<RelayRequest>(&line);
        assert_eq!(parsed.is_ok(), to_relay, "{line}");
        if let Ok(frame) = parsed {
            assert_eq!(serde_json::to_value(frame).unwrap(), expected);
        }
        let parsed = serde_json::from_str::<RelayResponse>(&line);
        assert_eq!(parsed.is_ok(), from_relay, "{line}");
        if let Ok(frame) = parsed {
            assert_eq!(serde_json::to_value(frame).unwrap(), expected);
        }
    }
}

#[test]
fn direct_v2_round_trips() {
    for expected in fixture_lines(include_str!("../../fixtures/direct-v2.jsonl")) {
        let line = expected.to_string();
        let kind = expected["type"].as_str().unwrap();
        let request_ok = serde_json::from_str::<DirectRequest>(&line);
        let response_ok = serde_json::from_str::<DirectResponse>(&line);
        match kind {
            "pair_claim" => {
                assert!(request_ok.is_ok(), "{line}");
                assert!(response_ok.is_err(), "{line}");
            }
            "hello" | "handshake" | "data" | "error" => {
                assert!(request_ok.is_ok(), "{line}");
                assert!(response_ok.is_ok(), "{line}");
            }
            other => panic!("unexpected direct frame type {other}"),
        }
        if let Ok(frame) = request_ok {
            assert_eq!(serde_json::to_value(frame).unwrap(), expected);
        }
        if let Ok(frame) = response_ok {
            assert_eq!(serde_json::to_value(frame).unwrap(), expected);
        }
    }
}

#[test]
fn relay_v2_rejects_v1_and_ambiguous_frames() {
    for line in [
        r#"{"v":1,"type":"pair_list"}"#,
        r#"{"type":"pair_list"}"#,
        r#"{"v":2,"v":2,"type":"pair_list"}"#,
        r#"{"v":2,"type":"pair_list","type":"pair_list"}"#,
        r#"{"v":2,"type":"pair_list","extra":true}"#,
        r#"{"v":2,"type":"splice","pairing_id":"a","pairing_id":"b"}"#,
        r#"{"v":2,"type":"hello","role":"host","device_id":"a","public_key":"b","token":"c"}"#,
        r#"{"v":2,"type":"hello","role":"mobile","public_key":"key","name":"x"}"#,
        r#"{"v":2,"type":"hello","device_id":"a","token":"b","role":"host"}"#,
        r#"{"v":2,"type":"pair_handshake","pairing_id":"a","payload":"YQ","droppable":true}"#,
        r#"{"v":2,"type":"data","pairing_id":"a","payload":"YQ","droppable":null}"#,
        r#"{"v":2,"type":"pair_claim","code":"abc","phone_id":"phone","public_key":"key"}"#,
        r#"{"v":2,"type":"offer_register","pairing_id":"a","code":"c"}"#,
        r#"{"v":2,"type":"pair_code","code":"a","expires_at":1}"#,
        r#"{"v":2,"type":"error","error":"not_a_real_error"}"#,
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
        r#"{"v":2,"type":"pair_status","pairing_id":"a","peer_id":"b","public_key":"key","state":"active","confirmed":true,"expires_at":42}"#,
        r#"{"v":2,"type":"pair_status","pairing_id":"a","peer_id":"b","public_key":"key","state":"pending","confirmed":false}"#,
        r#"{"v":2,"type":"pair_status","pairing_id":"a","peer_id":"b","public_key":"key","state":"pending","confirmed":false,"expires_at":null}"#,
    ] {
        assert!(
            serde_json::from_str::<RelayResponse>(line).is_err(),
            "{line}"
        );
    }
    let active: RelayResponse = serde_json::from_str(
        r#"{"v":2,"type":"pair_status","pairing_id":"a","peer_id":"b","public_key":"key","state":"active","confirmed":true}"#,
    )
    .unwrap();
    let serde_json::Value::Object(encoded) = serde_json::to_value(active).unwrap() else {
        panic!()
    };
    assert!(!encoded.contains_key("expires_at"));
}

#[test]
fn direct_v2_rejects_v1_and_mixed_fields() {
    for line in [
        r#"{"v":1,"type":"hello","host_id":"h","pairing_id":"p","mode":"pair"}"#,
        r#"{"type":"hello","host_id":"h","pairing_id":"p","mode":"pair"}"#,
        r#"{"v":2,"type":"hello","host_id":"h","pairing_id":"p","mode":"pair","role":"mobile"}"#,
        r#"{"v":2,"type":"hello","host_id":"h","pairing_id":"p","mode":"unknown"}"#,
        r#"{"v":2,"type":"pair_claim","code":"c","phone_id":"p"}"#,
        r#"{"v":2,"type":"pair_claim","code":"c","phone_id":"p","public_key":"k","host_id":"h"}"#,
        r#"{"v":2,"type":"data","payload":"YQ","pairing_id":"p"}"#,
        r#"{"v":2,"type":"error","error":"unknown"}"#,
    ] {
        assert!(
            serde_json::from_str::<DirectRequest>(line).is_err(),
            "{line}"
        );
    }
    let host_pair_claim =
        r#"{"v":2,"type":"pair_claim","code":"c","phone_id":"p","public_key":"k"}"#;
    assert!(serde_json::from_str::<DirectResponse>(host_pair_claim).is_err());
}

#[test]
fn error_codes_cover_all_fixture_values() {
    let covered: Vec<ErrorCode> = fixture_lines(include_str!("../../fixtures/relay-v2.jsonl"))
        .filter_map(|frame| {
            (frame["type"] == "error")
                .then(|| serde_json::from_value::<ErrorCode>(frame["error"].clone()).unwrap())
        })
        .collect();
    for code in [
        ErrorCode::UnsupportedVersion,
        ErrorCode::BadFrame,
        ErrorCode::Unauthorized,
        ErrorCode::Forbidden,
        ErrorCode::InvalidCode,
        ErrorCode::InvalidPairing,
        ErrorCode::DeviceConflict,
        ErrorCode::PeerOffline,
        ErrorCode::RateLimited,
        ErrorCode::PushUnavailable,
        ErrorCode::Internal,
    ] {
        assert!(covered.contains(&code), "missing fixture for {code:?}");
    }
}

#[test]
fn invite_v2_fixtures_round_trip() {
    let raw = include_str!("../../fixtures/invite-v2.txt");
    let lines: Vec<&str> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    assert_eq!(lines.len(), 2);
    let online = Invite::parse(lines[0]).unwrap();
    assert_eq!(online.host, "host_01");
    assert_eq!(online.pairing, "pair_01");
    assert_eq!(
        online.relay.as_deref(),
        Some("wss://relay.example.com/v2/ws")
    );
    assert_eq!(
        online.direct,
        [
            "ws://192.168.1.20:6769/v2/link",
            "ws://[fd00::20]:6769/v2/link"
        ]
    );
    assert_eq!(online.to_url().unwrap(), lines[0]);

    let offline = Invite::parse(lines[1]).unwrap();
    assert_eq!(offline.host, "host_02");
    assert_eq!(offline.relay, None);
    assert_eq!(offline.direct, ["ws://192.168.1.30:6769/v2/link"]);
    assert_eq!(offline.to_url().unwrap(), lines[1]);
}

#[test]
fn invite_v2_validates_endpoints_and_anchors_inputs() {
    let mut invite = Invite::parse(
        include_str!("../../fixtures/invite-v2.txt")
            .lines()
            .next()
            .unwrap(),
    )
    .unwrap();
    invite.relay = Some("wss://relay.example.com/".into());
    invite.direct = vec![
        "ws://192.168.1.20:6769".into(),
        "ws://10.0.0.5/v2/link".into(),
        "ws://100.64.1.2:6769".into(),
        "ws://[fe80::1]:6769".into(),
    ];
    let normalized = invite.to_url().unwrap();
    assert!(normalized.contains("relay=wss%3A%2F%2Frelay.example.com%2Fv2%2Fws"));
    assert!(normalized.contains("direct=ws%3A%2F%2F192.168.1.20%3A6769%2Fv2%2Flink"));
    assert!(Invite::parse(&normalized).unwrap() == Invite::parse(&normalized).unwrap());

    for endpoint in [
        "ws://10.1.2.3:6769/v2/link",
        "ws://172.16.0.1:6769/v2/link",
        "ws://192.168.1.2:6769/v2/link",
        "ws://169.254.1.2:6769/v2/link",
        "ws://100.64.0.1:6769/v2/link",
        "ws://[fc00::1]:6769/v2/link",
        "ws://[fe80::1]:6769/v2/link",
        "ws://workstation.local:6769/v2/link",
        "ws://localhost:6769/v2/link",
    ] {
        let mut candidate = Invite::parse(
            include_str!("../../fixtures/invite-v2.txt")
                .lines()
                .next()
                .unwrap(),
        )
        .unwrap();
        candidate.direct = vec![endpoint.into()];
        assert!(candidate.to_url().is_ok(), "rejected {endpoint}");
    }
    for endpoint in [
        "ws://8.8.8.8:6769/v2/link",
        "ws://172.32.0.1:6769/v2/link",
        "ws://100.128.0.1:6769/v2/link",
        "ws://example.com:6769/v2/link",
        "wss://192.168.1.2:6769/v2/link",
        "http://192.168.1.2:6769/v2/link",
        "ws://192.168.1.2:6769/v1/link",
        "ws://192.168.1.2:6769/v2/link?token=x",
        "ws://192.168.1.2:6769/v2/link#f",
    ] {
        let mut candidate = Invite::parse(
            include_str!("../../fixtures/invite-v2.txt")
                .lines()
                .next()
                .unwrap(),
        )
        .unwrap();
        candidate.direct = vec![endpoint.into()];
        assert_eq!(
            candidate.to_url(),
            Err(InviteError::Address),
            "accepted {endpoint}"
        );
    }
}

#[test]
fn invite_v2_rejects_legacy_and_malformed_links() {
    let valid = include_str!("../../fixtures/invite-v2.txt")
        .lines()
        .next()
        .unwrap()
        .trim();
    assert_eq!(
        Invite::parse("peno://pair?v=1&relay=wss://relay.example.com/v1/ws&ticket=chat1:a:b:c:d"),
        Err(InviteError::Version)
    );
    assert_eq!(
        Invite::parse("chat1:host:key:code:secret"),
        Err(InviteError::Malformed)
    );
    assert_eq!(
        Invite::parse("https://example.com"),
        Err(InviteError::Malformed)
    );
    assert_eq!(
        Invite::parse(&valid.replacen("v=2", "v=2&v=2", 1)),
        Err(InviteError::Malformed)
    );
    assert_eq!(
        Invite::parse(&format!("{valid}&extra=1")),
        Err(InviteError::Malformed)
    );
    assert_eq!(
        Invite::parse(&format!("{valid}&host=other")),
        Err(InviteError::Malformed)
    );
    let mut too_many = valid.to_owned();
    for _ in 0..3 {
        too_many.push_str("&direct=ws%3A%2F%2F192.168.1.20%3A6769%2Fv2%2Flink");
    }
    assert_eq!(Invite::parse(&too_many), Err(InviteError::Size));
    assert_eq!(
        Invite::parse(&valid.replace(
            "relay=wss%3A%2F%2Frelay.example.com%2Fv2%2Fws",
            "relay=ws%3A%2F%2Frelay.example.com%2Fv2%2Fws"
        )),
        Err(InviteError::Address)
    );
    assert_eq!(
        Invite::parse(&valid.replace(
            "relay=wss%3A%2F%2Frelay.example.com%2Fv2%2Fws",
            "relay=wss%3A%2F%2Frelay.example.com%2Fv1%2Fws"
        )),
        Err(InviteError::Address)
    );
    let encoding = valid
        .replace(
            "key=AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8",
            "key=AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=",
        )
        .replace("&direct=ws%3A%2F%2F192.168.1.20%3A6769%2Fv2%2Flink", "")
        .replace(
            "&direct=ws%3A%2F%2F%5Bfd00%3A%3A20%5D%3A6769%2Fv2%2Flink",
            "",
        );
    assert_eq!(Invite::parse(&encoding), Err(InviteError::Encoding));
    assert_eq!(
        Invite::parse(&valid.replace("code=cde0123456789abcdef0123456789ab", "code=short")),
        Err(InviteError::Encoding)
    );
    let mut no_endpoints = Invite::parse(valid).unwrap();
    no_endpoints.relay = None;
    no_endpoints.direct.clear();
    assert_eq!(no_endpoints.to_url(), Err(InviteError::Address));
    assert_eq!(
        Invite::parse(
            "peno://pair?v=2&host=host_01&key=AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8&pairing=pair_01&code=cde0123456789abcdef0123456789ab&secret=ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8"
        ),
        Err(InviteError::Address)
    );
}

#[test]
fn link_version_and_prologue_bind_the_transport() {
    assert_eq!(VERSION, 2);
    assert_eq!(
        prologue(Transport::Relay, "host_01", "phone_01", "pair_01"),
        "peno-link-v2\nrelay\nhost_01\nphone_01\npair_01"
    );
    assert_eq!(
        prologue(Transport::Direct, "host_01", "phone_01", "pair_01"),
        "peno-link-v2\ndirect\nhost_01\nphone_01\npair_01"
    );
}
