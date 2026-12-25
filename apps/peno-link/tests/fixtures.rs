use peno_link::invite;
use peno_link::transport::{direct, relay};
use serde_json::Value;

const RELAY: &str = include_str!("../../../protocol/fixtures/relay-v2.jsonl");
const DIRECT: &str = include_str!("../../../protocol/fixtures/direct-v2.jsonl");
const INVITES: &str = include_str!("../../../protocol/fixtures/invite-v2.txt");

fn lines(source: &str) -> Vec<&str> {
    source
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect()
}

#[derive(Clone, Copy)]
enum Direction {
    Request,
    Response,
    Either,
}

fn relay_direction(kind: &str) -> Direction {
    match kind {
        "welcome" | "offer_registered" | "pair_status" | "pairs" | "splice_status" | "unpaired"
        | "push_registered" | "push_result" | "error" => Direction::Response,
        "hello" | "offer_register" | "pair_claim" | "pair_confirm" | "pair_list" | "splice"
        | "unpair" | "device_revoke" | "push_register" | "push_request" => Direction::Request,
        "pair_handshake" | "data" => Direction::Either,
        other => panic!("unknown relay fixture frame {other}"),
    }
}

#[test]
fn relay_v2_fixtures_decode_strictly_and_round_trip() {
    for (index, line) in lines(RELAY).into_iter().enumerate() {
        let value: Value = serde_json::from_str(line).unwrap();
        let kind = value["type"].as_str().unwrap();
        match relay_direction(kind) {
            Direction::Request => {
                let frame = relay::decode_request(line)
                    .unwrap_or_else(|error| panic!("line {}: {error}", index + 1));
                assert_eq!(serde_json::to_value(&frame).unwrap(), value);
                let encoded = relay::encode_request(&frame).unwrap();
                assert_eq!(
                    serde_json::to_value(relay::decode_request(&encoded).unwrap()).unwrap(),
                    value
                );
                assert!(relay::decode_response(line).is_err());
            }
            Direction::Response => {
                let frame = relay::decode_response(line)
                    .unwrap_or_else(|error| panic!("line {}: {error}", index + 1));
                assert_eq!(serde_json::to_value(&frame).unwrap(), value);
                let encoded = relay::encode_response(&frame).unwrap();
                assert_eq!(
                    serde_json::to_value(relay::decode_response(&encoded).unwrap()).unwrap(),
                    value
                );
                assert!(relay::decode_request(line).is_err());
            }
            Direction::Either => {
                let request = relay::decode_request(line).unwrap();
                assert_eq!(serde_json::to_value(&request).unwrap(), value);
                let response = relay::decode_response(line).unwrap();
                assert_eq!(serde_json::to_value(&response).unwrap(), value);
            }
        }
    }
}

#[test]
fn direct_v2_fixtures_decode_strictly_and_round_trip() {
    for (index, line) in lines(DIRECT).into_iter().enumerate() {
        let value: Value = serde_json::from_str(line).unwrap();
        let kind = value["type"].as_str().unwrap();
        let request = direct::decode_request(line)
            .unwrap_or_else(|error| panic!("line {}: {error}", index + 1));
        assert_eq!(serde_json::to_value(&request).unwrap(), value);
        let encoded = direct::encode_request(&request).unwrap();
        assert_eq!(
            serde_json::to_value(direct::decode_request(&encoded).unwrap()).unwrap(),
            value
        );
        match kind {
            "pair_claim" => assert!(direct::decode_response(line).is_err()),
            "hello" | "handshake" | "data" | "error" => {
                let response = direct::decode_response(line).unwrap();
                assert_eq!(serde_json::to_value(&response).unwrap(), value);
            }
            other => panic!("unknown direct fixture frame {other}"),
        }
    }
}

#[test]
fn invite_v2_fixtures_round_trip_canonically() {
    for line in lines(INVITES) {
        let parsed = invite::parse(line).unwrap();
        assert_eq!(invite::encode(&parsed).unwrap(), line);
        assert!(invite::is_invitation(line));
    }
}
