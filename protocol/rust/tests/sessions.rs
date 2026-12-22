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
        r#"{"id":1,"command":{"type":"stop"}}"#,
        r#"{"id":1,"command":{"type":"stop","session":7,"force":true}}"#,
        r#"{"id":1,"command":{"type":"respond","session":7,"request_id":"req_1"}}"#,
        r#"{"id":1,"command":{"type":"respond","session":7,"request_id":"req_1","decision":"maybe"}}"#,
        r#"{"id":1,"command":{"type":"respond","session":7,"request_id":"req_1","decision":"deny","extra":true}}"#,
        r#"{"id":1,"command":{"type":"history","session":7}}"#,
        r#"{"id":1,"command":{"type":"history","session":7,"before":-1}}"#,
        r#"{"id":1,"command":{"type":"history","session":7,"before":3,"extra":true}}"#,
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
        r#"{"reply":1,"view":{"type":"sessions","workspace":"example","agent":null,"sessions":[],"truncated":false}}"#,
        r#"{"reply":1,"view":{"type":"conversation","session":{"id":7,"title":"t","agent":"claude","status":"idle","writable":true},"messages":[],"interaction":null,"truncated":false,"capabilities":{"stop":true,"approvals":true,"allow_always":true}}}"#,
        r#"{"reply":1,"view":{"type":"conversation","session":{"id":7,"title":"t","agent":"claude","status":"idle","writable":true},"messages":[],"interaction":{"type":"approval","request_id":"r","tool":"Write"},"has_more":false,"truncated":false,"capabilities":{"stop":true,"approvals":true,"allow_always":true}}}"#,
        r#"{"reply":1,"view":{"type":"conversation","session":{"id":7,"title":"t","agent":"claude","status":"idle","writable":true},"messages":[],"interaction":null,"has_more":false,"truncated":false,"capabilities":{"stop":true,"approvals":true}}}"#,
        r#"{"reply":1,"view":{"type":"conversation","session":{"id":7,"title":"t","agent":"claude","status":"idle","writable":true},"messages":[],"interaction":{"type":"approval","request_id":"r","tool":"Write","summary":"x","extra":true},"has_more":false,"truncated":false,"capabilities":{"stop":true,"approvals":true,"allow_always":true}}}"#,
        r#"{"reply":1,"view":{"type":"conversation","session":{"id":7,"title":"t","agent":"claude","status":"idle","writable":true},"messages":[],"interaction":null,"has_more":false,"truncated":false,"capabilities":{"stop":true,"approvals":true,"allow_always":true,"extra":true}}}"#,
        r#"{"reply":1,"view":{"type":"conversation","session":{"id":7,"title":"t","agent":"claude","status":"idle","writable":true},"messages":[{"type":"assistant","id":1,"text":"x"}],"interaction":null,"has_more":false,"truncated":false,"capabilities":{"stop":true,"approvals":true,"allow_always":true}}}"#,
        r#"{"reply":1,"view":{"type":"conversation","session":{"id":7,"title":"t","agent":"claude","status":"idle","writable":true},"messages":[{"type":"system","id":1,"text":"x"}],"interaction":null,"has_more":false,"truncated":false,"capabilities":{"stop":true,"approvals":true,"allow_always":true}}}"#,
        r#"{"reply":1,"view":{"type":"conversation","session":{"id":7,"title":"t","agent":"claude","status":"idle","writable":true},"messages":[{"type":"tool","id":1,"name":"Bash","summary":"ls","status":"unknown","output":null}],"interaction":null,"has_more":false,"truncated":false,"capabilities":{"stop":true,"approvals":true,"allow_always":true}}}"#,
        r#"{"reply":1,"view":{"type":"conversation","session":{"id":7,"title":"t","agent":"claude","status":"idle","writable":true},"messages":[{"type":"notice","id":1,"text":"x","tone":"fatal"}],"interaction":null,"has_more":false,"truncated":false,"capabilities":{"stop":true,"approvals":true,"allow_always":true}}}"#,
        r#"{"reply":1,"view":{"type":"history","session":7,"messages":[],"has_more":false}}"#,
        r#"{"reply":1,"view":{"type":"history","session":7,"messages":[],"has_more":false,"truncated":false,"extra":true}}"#,
        r#"{"reply":1,"view":{"type":"sessions","workspace":"example","agent":null,"sessions":[],"truncated":false,"capabilities":{"stop":true,"approvals":true,"allow_always":true},"extra":true}}"#,
    ] {
        assert!(serde_json::from_str::<Update>(line).is_err(), "{line}");
    }
}
