use native_agent_protocol::app::{Query, Update};
use serde_json::Value;

#[test]
fn sessions_v1_round_trips() {
    for line in include_str!("../../fixtures/sessions-v1.jsonl").lines() {
        let expected: Value = serde_json::from_str(line).unwrap();
        let query = serde_json::from_str::<Query>(line);
        let update = serde_json::from_str::<Update>(line);
        let actual = if expected.get("command").is_some() {
            assert!(update.is_err(), "{line}");
            serde_json::to_value(query.unwrap()).unwrap()
        } else {
            assert!(query.is_err(), "{line}");
            serde_json::to_value(update.unwrap()).unwrap()
        };
        assert_eq!(actual, expected, "{line}");
    }
}

#[test]
fn queries_reject_unexpected_fields_and_bad_commands() {
    for line in [
        r#"{"id":1,"command":{"type":"list"},"extra":true}"#,
        r#"{"id":1,"command":{"type":"list","session":7}}"#,
        r#"{"id":1,"command":{"type":"new","agent":"claude"}}"#,
        r#"{"id":1,"command":{"type":"open","session":-1}}"#,
        r#"{"id":1,"command":{"type":"send","session":7}}"#,
        r#"{"id":1,"command":{"type":"delete","session":7}}"#,
    ] {
        assert!(serde_json::from_str::<Query>(line).is_err(), "{line}");
    }
}

#[test]
fn updates_reject_unexpected_fields_and_bad_views() {
    for line in [
        r#"{"reply":1,"view":{"type":"error","reason":"busy"},"extra":true}"#,
        r#"{"reply":1,"view":{"type":"error","reason":"busy","extra":true}}"#,
        r#"{"reply":1,"view":{"type":"error","reason":"unknown"}}"#,
        r#"{"reply":1,"view":{"type":"list"}}"#,
    ] {
        assert!(serde_json::from_str::<Update>(line).is_err(), "{line}");
    }
}
