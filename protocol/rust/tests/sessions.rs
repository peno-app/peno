use peno_protocol::app::{Query, Update};
use serde_json::Value;

#[test]
fn app_v2_round_trips() {
    for line in include_str!("../../fixtures/app-v2.jsonl").lines() {
        let expected: Value = serde_json::from_str(line).unwrap();
        let query = serde_json::from_str::<Query>(line);
        let update = serde_json::from_str::<Update>(line);
        let actual = if expected.get("type").is_some() {
            serde_json::to_value(
                serde_json::from_str::<peno_protocol::app::HostFrame>(line).unwrap(),
            )
            .unwrap()
        } else if expected.get("command").is_some() {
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
fn directory_frames_round_trip_without_dropping_or_reordering_rows() {
    use peno_protocol::app::{DirectoryReceiver, MAX_FRAME_BYTES, View};
    let frames: Vec<Update> = include_str!("../../fixtures/app-v2.jsonl")
        .lines()
        .filter_map(|line| serde_json::from_str::<Update>(line).ok())
        .filter(|update| update.reply == 25)
        .collect();
    let mut receiver = DirectoryReceiver::default();
    assert!(receiver.push(frames[0].clone()).unwrap().is_none());
    let mut update = receiver.push(frames[1].clone()).unwrap().unwrap();
    let View::Workspaces {
        workspaces, agents, ..
    } = &mut update.view
    else {
        panic!()
    };
    assert_eq!(workspaces[1].sessions.len(), 2);
    assert!(agents.iter().any(|agent| agent.id == "pi"));
    assert_eq!(update.clone().into_frames().unwrap(), [update.clone()]);
    let View::Workspaces { workspaces, .. } = &mut update.view else {
        panic!()
    };
    let sample = workspaces[1].sessions[0].clone();
    workspaces[1].sessions = (1..=600)
        .map(|id| peno_protocol::app::Session {
            id,
            title: "\0界\"".repeat(20),
            last_message: Some("Preview".repeat(10)),
            ..sample.clone()
        })
        .collect();
    workspaces.push(workspaces[0].clone());
    workspaces[2].id = 3;
    for reply in [0, u64::MAX] {
        update.reply = reply;
        let parts = update.clone().into_frames().unwrap();
        assert!(parts.len() > 2);
        let count = parts.len();
        for (i, part) in parts.into_iter().enumerate() {
            let bytes = serde_json::to_vec(&part).unwrap();
            assert!(bytes.len() <= MAX_FRAME_BYTES);
            let complete = receiver
                .push(serde_json::from_slice(&bytes).unwrap())
                .unwrap();
            assert_eq!(complete.as_ref(), (i + 1 == count).then_some(&update));
        }
    }
    assert!(receiver.push(frames[0].clone()).unwrap().is_none());
    assert!(receiver.push(update).is_err());
}

#[test]
fn usage_views_are_backward_compatible_with_older_capabilities() {
    use peno_protocol::app::{Capabilities, View};
    let caps: Capabilities = serde_json::from_str(
        r#"{"stop":true,"approvals":true,"allow_always":true,"queue":true,"controls":true,"manage":true}"#,
    )
    .unwrap();
    assert!(!caps.quotas);
    let view: View = serde_json::from_str(
        r#"{"type":"usage","quotas":[{"provider":"claude"}],"capabilities":{"stop":true,"approvals":true,"allow_always":true,"queue":true,"controls":true,"manage":true}}"#,
    )
    .unwrap();
    let View::Usage { quotas, .. } = view else {
        panic!()
    };
    assert_eq!(quotas.len(), 1);
}

#[test]
fn views_never_carry_or_accept_icon_payloads() {
    for line in include_str!("../../fixtures/app-v2.jsonl").lines() {
        let Ok(update) = serde_json::from_str::<Update>(line) else {
            continue;
        };
        let value = serde_json::to_value(update).unwrap();
        let view = value.get("view").unwrap();
        assert!(view.get("agent_icons").is_none());
        assert!(view.get("provider_icons").is_none());
    }

    for legacy in [
        r#"{"reply":1,"view":{"type":"workspaces","active":0,"workspaces":[],"agent":null,"agents":[],"agent_icons":{},"capabilities":{"stop":false,"approvals":false,"allow_always":false,"queue":false,"controls":false,"manage":false},"more":false}}"#,
        r#"{"reply":1,"view":{"type":"sessions","workspace":"w","agent":null,"agents":[],"agent_icons":{},"sessions":[],"truncated":false,"capabilities":{"stop":false,"approvals":false,"allow_always":false,"queue":false,"controls":false,"manage":false}}}"#,
        r#"{"reply":1,"view":{"type":"usage","quotas":[],"provider_icons":{},"capabilities":{"stop":false,"approvals":false,"allow_always":false,"queue":false,"controls":false,"manage":false}}}"#,
    ] {
        assert!(serde_json::from_str::<Update>(legacy).is_err(), "{legacy}");
    }
}

#[test]
fn session_activity_is_optional_and_unsigned() {
    use peno_protocol::app::Session;
    let row = serde_json::json!({"id":7,"title":"t","agent":"claude","status":"idle","writable":true,"pinned":false});
    let legacy: Session = serde_json::from_value(row.clone()).unwrap();
    assert_eq!(legacy.updated_at_ms, None);
    assert_eq!(legacy.agent_id, None);
    assert_eq!(legacy.last_message, None);
    let mut invalid = row.clone();
    invalid["last_message"] = Value::from(5);
    assert!(serde_json::from_value::<Session>(invalid).is_err());
    let mut invalid = row;
    invalid["updated_at_ms"] = Value::from(-1);
    assert!(serde_json::from_value::<Session>(invalid).is_err());
}

#[test]
fn queries_reject_unexpected_fields_and_bad_commands() {
    for line in [
        r#"{"id":1,"command":{"type":"list"},"extra":true}"#,
        r#"{"id":1,"command":{"type":"list","session":7}}"#,
        r#"{"id":1,"command":{"type":"new","agent":5}}"#,
        r#"{"id":1,"command":{"type":"open","session":-1}}"#,
        r#"{"id":1,"command":{"type":"send","session":7}}"#,
        r#"{"id":1,"command":{"type":"delete"}}"#,
        r#"{"id":1,"command":{"type":"delete","session":7,"force":true}}"#,
        r#"{"id":1,"command":{"type":"stop"}}"#,
        r#"{"id":1,"command":{"type":"stop","session":7,"force":true}}"#,
        r#"{"id":1,"command":{"type":"respond","session":7,"request_id":"req_1"}}"#,
        r#"{"id":1,"command":{"type":"respond","session":7,"request_id":"req_1","decision":"maybe"}}"#,
        r#"{"id":1,"command":{"type":"respond","session":7,"request_id":"req_1","decision":"deny","extra":true}}"#,
        r#"{"id":1,"command":{"type":"history","session":7}}"#,
        r#"{"id":1,"command":{"type":"history","session":7,"before":-1}}"#,
        r#"{"id":1,"command":{"type":"history","session":7,"before":3,"extra":true}}"#,
        r#"{"id":1,"command":{"type":"skills","session":7,"offset":-1}}"#,
        r#"{"id":1,"command":{"type":"skills","offset":0}}"#,
        r#"{"id":1,"command":{"type":"rename","session":7}}"#,
        r#"{"id":1,"command":{"type":"pin","session":7}}"#,
        r#"{"id":1,"command":{"type":"pin","session":7,"pinned":"yes"}}"#,
        r#"{"id":1,"command":{"type":"archive","session":7}}"#,
        r#"{"id":1,"command":{"type":"set_model","session":7}}"#,
        r#"{"id":1,"command":{"type":"set_model","session":7,"id":"sonnet","extra":true}}"#,
        r#"{"id":1,"command":{"type":"set_effort","session":7,"effort":5}}"#,
        r#"{"id":1,"command":{"type":"set_permission_mode","session":7}}"#,
        r#"{"id":1,"command":{"type":"unknown","session":7}}"#,
        r#"{"id":1,"command":{"type":"quotas","provider":"claude"}}"#,
        r#"{"id":1,"command":{"type":"refresh_quotas","provider":5}}"#,
        r#"{"id":1,"command":{"type":"refresh_quotas","extra":true}}"#,
    ] {
        assert!(serde_json::from_str::<Query>(line).is_err(), "{line}");
    }
}

#[test]
fn updates_reject_unexpected_fields_and_bad_views() {
    let session =
        r#"{"id":7,"title":"t","agent":"claude","status":"idle","writable":true,"pinned":false}"#;
    let controls = r#"{"model":null,"models":[],"effort":null,"effort_options":[],"allow_default_effort":false,"permission_mode":"ask","permission_modes":["ask"]}"#;
    let caps = r#"{"stop":true,"approvals":true,"allow_always":true,"queue":true,"controls":true,"manage":true}"#;
    let cases = [
        r#"{"reply":1,"view":{"type":"error","reason":"busy"},"extra":true}"#.to_owned(),
        r#"{"reply":1,"view":{"type":"error","reason":"busy","extra":true}}"#.to_owned(),
        r#"{"reply":1,"view":{"type":"error","reason":"unknown"}}"#.to_owned(),
        r#"{"reply":1,"view":{"type":"list"}}"#.to_owned(),
        r#"{"reply":1,"view":{"type":"sessions","workspace":"example","agent":null,"agents":[],"sessions":[],"truncated":false}}"#.to_owned(),
        format!(
            r#"{{"reply":1,"view":{{"type":"conversation","session":{session},"messages":[],"interaction":null,"queued":[],"controls":{controls},"has_more":false,"truncated":false,"capabilities":{caps},"extra":true}}}}"#
        ),
        format!(
            r#"{{"reply":1,"view":{{"type":"conversation","session":{session},"messages":[],"interaction":{{"type":"approval","request_id":"r","tool":"Write"}},"queued":[],"controls":{controls},"has_more":false,"truncated":false,"capabilities":{caps}}}}}"#
        ),
        format!(
            r#"{{"reply":1,"view":{{"type":"conversation","session":{session},"messages":[],"interaction":null,"queued":[],"controls":{controls},"has_more":false,"truncated":false,"capabilities":{{"stop":true,"approvals":true,"allow_always":true}}}}}}"#
        ),
        format!(
            r#"{{"reply":1,"view":{{"type":"conversation","session":{session},"messages":[{{"type":"assistant","id":1,"text":"x"}}],"interaction":null,"queued":[],"controls":{controls},"has_more":false,"truncated":false,"capabilities":{caps}}}}}"#
        ),
        format!(
            r#"{{"reply":1,"view":{{"type":"conversation","session":{session},"messages":[{{"type":"system","id":1,"text":"x"}}],"interaction":null,"queued":[],"controls":{controls},"has_more":false,"truncated":false,"capabilities":{caps}}}}}"#
        ),
        format!(
            r#"{{"reply":1,"view":{{"type":"conversation","session":{session},"messages":[{{"type":"tool","id":1,"name":"Bash","summary":"ls","status":"unknown","output":null}}],"interaction":null,"queued":[],"controls":{controls},"has_more":false,"truncated":false,"capabilities":{caps}}}}}"#
        ),
        format!(
            r#"{{"reply":1,"view":{{"type":"conversation","session":{session},"messages":[{{"type":"notice","id":1,"text":"x","tone":"fatal"}}],"interaction":null,"queued":[],"controls":{controls},"has_more":false,"truncated":false,"capabilities":{caps}}}}}"#
        ),
        r#"{"reply":1,"view":{"type":"skills","session":7,"skills":[{"token":"/ship","description":"","path":"secret"}],"has_more":false}}"#.to_owned(),
        r#"{"reply":1,"view":{"type":"history","session":7,"messages":[],"has_more":false}}"#.to_owned(),
        r#"{"reply":1,"view":{"type":"history","session":7,"messages":[],"has_more":false,"truncated":false,"extra":true}}"#.to_owned(),
        format!(
            r#"{{"reply":1,"view":{{"type":"sessions","workspace":"example","agent":null,"agents":[],"sessions":[],"truncated":false,"capabilities":{caps},"extra":true}}}}"#
        ),
        format!(
            r#"{{"reply":1,"view":{{"type":"usage","quotas":[{{"provider":"claude","status":"ready","windows":[],"extra":1}}],"capabilities":{caps}}}}}"#
        ),
        format!(
            r#"{{"reply":1,"view":{{"type":"usage","quotas":[{{"provider":"claude","error":{{"code":"unknown"}}}}],"capabilities":{caps}}}}}"#
        ),
    ];
    for line in cases {
        assert!(serde_json::from_str::<Update>(&line).is_err(), "{line}");
    }
}
