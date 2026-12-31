use peno_protocol::app::{Query, Update};
use serde_json::Value;

#[test]
fn app_v2_round_trips() {
    for line in include_str!("../../fixtures/app-v2.jsonl").lines() {
        let expected: Value = serde_json::from_str(line).unwrap();
        let query = serde_json::from_str::<Query>(line);
        let update = serde_json::from_str::<Update>(line);
        let actual = if matches!(
            expected.get("type").and_then(Value::as_str),
            Some("pong" | "host_name")
        ) {
            assert!(query.is_err(), "{line}");
            assert!(update.is_err(), "{line}");
            assert!(
                serde_json::from_str::<peno_protocol::app::HostFrame>(line).is_err(),
                "host events are host-to-phone only: {line}"
            );
            serde_json::to_value(serde_json::from_str::<peno_protocol::app::HostOut>(line).unwrap())
                .unwrap()
        } else if expected.get("type").is_some() {
            assert!(
                serde_json::from_str::<peno_protocol::app::HostOut>(line).is_err(),
                "phone frames are phone-to-host only: {line}"
            );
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
    // A different single-frame reply does not poison or fail the pending snapshot.
    let other = receiver
        .push(update)
        .unwrap()
        .expect("other reply passes through");
    assert_eq!(other.reply, u64::MAX);
    let completed = receiver.push(frames[1].clone()).unwrap().unwrap();
    assert_eq!(completed.reply, 25);
}

#[test]
fn directory_receiver_passes_through_interleaved_views_without_losing_pending() {
    use peno_protocol::app::{DirectoryReceiver, View};
    let base: Update = serde_json::from_value(serde_json::json!({
        "reply": 7,
        "view": {
            "type": "workspaces", "active": 1, "agent": "claude",
            "agents": [],
            "workspaces": [{"id": 1, "name": "w", "sessions": [], "truncated": false}],
            "capabilities": {"stop": true, "approvals": true, "allow_always": true, "queue": true, "controls": true, "manage": true},
            "more": true
        }
    }))
    .unwrap();
    let mut continuation = base.clone();
    if let View::Workspaces { more, .. } = &mut continuation.view {
        *more = false;
    }
    continuation.reply = 7;

    let mut receiver = DirectoryReceiver::default();
    assert!(receiver.push(base.clone()).unwrap().is_none());
    // Unsolicited background view (reply=0, non-Workspaces) interleaved mid-snapshot.
    let background = Update {
        reply: 0,
        view: View::Error {
            reason: peno_protocol::app::Problem::Busy,
        },
    };
    assert_eq!(receiver.push(background.clone()).unwrap(), Some(background));
    // Single-frame reply to another request interleaved mid-snapshot.
    let other_sessions = Update {
        reply: 8,
        view: View::Workspaces {
            active: 2,
            workspaces: vec![],
            agent: None,
            agents: vec![],
            capabilities: peno_protocol::app::Capabilities::default(),
            more: false,
        },
    };
    assert!(receiver.push(other_sessions).unwrap().is_some());
    let done = receiver
        .push(continuation)
        .unwrap()
        .expect("snapshot completes");
    assert_eq!(done.reply, 7);
    let View::Workspaces { more, agent, .. } = done.view else {
        panic!("workspaces view")
    };
    assert!(!more);
    assert_eq!(agent.as_deref(), Some("claude"));
}

#[test]
fn directory_receiver_stale_chunk_clears_poisoned_partial_snapshot() {
    use peno_protocol::app::{DirectoryReceiver, Problem, View};
    let mut broken = Update {
        reply: 7,
        view: View::Workspaces {
            active: 1,
            workspaces: vec![],
            agent: Some("claude".into()),
            agents: vec![],
            capabilities: Default::default(),
            more: true,
        },
    };
    let mut receiver = DirectoryReceiver::default();
    assert!(receiver.push(broken.clone()).unwrap().is_none());
    // Same reply and active, but empty continuation part is malformed/stale.
    let empty_chunk = broken.clone();
    assert_eq!(receiver.push(empty_chunk), Err(Problem::Stale));

    // After Stale, a fresh complete snapshot must not merge with stale state.
    if let View::Workspaces { more, .. } = &mut broken.view {
        *more = false;
    }
    broken.reply = 8;
    assert_eq!(receiver.push(broken.clone()).unwrap(), Some(broken.clone()));

    // Mismatched active workspace on the same reply is also stale and resets state.
    broken.reply = 9;
    if let View::Workspaces { more, .. } = &mut broken.view {
        *more = true;
    }
    assert!(receiver.push(broken.clone()).unwrap().is_none());
    if let View::Workspaces { active, more, .. } = &mut broken.view {
        *active = 99;
        *more = false;
    }
    assert_eq!(receiver.push(broken), Err(Problem::Stale));
    let fresh = Update {
        reply: 10,
        view: View::Workspaces {
            active: 1,
            workspaces: vec![],
            agent: None,
            agents: vec![],
            capabilities: Default::default(),
            more: false,
        },
    };
    assert_eq!(receiver.push(fresh.clone()).unwrap(), Some(fresh));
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
fn sessions_workspace_count_defaults_to_zero_when_omitted() {
    use peno_protocol::app::View;
    let omitted = r#"{"type":"sessions","workspace":"empty","agent":null,"agents":[],"sessions":[],"truncated":false,"capabilities":{"stop":false,"approvals":false,"allow_always":false,"queue":false,"controls":false,"manage":false}}"#;
    let view: View = serde_json::from_str(omitted).unwrap();
    let View::Sessions {
        workspace_count, ..
    } = &view
    else {
        panic!("expected sessions view")
    };
    assert_eq!(*workspace_count, 0);
    let encoded = serde_json::to_value(&view).unwrap();
    assert_eq!(encoded, serde_json::from_str::<Value>(omitted).unwrap());

    let explicit_zero = omitted.replace(
        r#""workspace":"empty","#,
        r#""workspace":"empty","workspace_count":0,"#,
    );
    let decoded: View = serde_json::from_str(&explicit_zero).unwrap();
    assert_eq!(decoded, view);
}

#[test]
fn session_activity_is_optional_and_unsigned() {
    use peno_protocol::app::Session;
    let row = serde_json::json!({"id":7,"title":"t","agent":"claude","status":"idle","writable":true,"pinned":false});
    let legacy: Session = serde_json::from_value(row.clone()).unwrap();
    assert_eq!(legacy.updated_at_ms, None);
    assert_eq!(legacy.agent_id, None);
    assert_eq!(legacy.last_message, None);
    assert!(!legacy.draft);
    let mut draft_row = row.clone();
    draft_row["draft"] = Value::from(true);
    let draft: Session = serde_json::from_value(draft_row).unwrap();
    assert!(draft.draft);
    assert_eq!(serde_json::to_value(&legacy).unwrap(), row);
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
        r#"{"id":1,"command":{"type":"new","agent":"codex","workspace":"studio"}}"#,
        r#"{"id":1,"command":{"type":"new","agent":"codex","workspace":-1}}"#,
        r#"{"id":1,"command":{"type":"new","agent":"codex","workspace":1.5}}"#,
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
        r#"{"id":1,"command":{"type":"rename_workspace","name":"x"}}"#,
        r#"{"id":1,"command":{"type":"rename_workspace","workspace":1,"name":5}}"#,
        r#"{"id":1,"command":{"type":"set_workspace_icon","workspace":1,"icon":5}}"#,
        r#"{"id":1,"command":{"type":"set_workspace_icon","workspace":1,"icon":"rocket","extra":true}}"#,
        r#"{"id":1,"command":{"type":"set_workspace_icon_image","workspace":1}}"#,
        r#"{"id":1,"command":{"type":"refresh_workspace_icon"}}"#,
        r#"{"id":1,"command":{"type":"load_workspace_icon","workspace":1}}"#,
        r#"{"id":1,"command":{"type":"load_workspace_icon","workspace":1,"hash":7}}"#,
        r#"{"id":1,"command":{"type":"remove_workspace"}}"#,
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

#[test]
fn latency_frames_round_trip_strictly() {
    use peno_protocol::app::{HostEvent, HostFrame, HostOut, PhoneFrame};
    let ping = PhoneFrame::Ping { id: 1 };
    assert_eq!(
        serde_json::to_value(&ping).unwrap(),
        serde_json::json!({"type": "ping", "id": 1})
    );
    let report = PhoneFrame::LatencyReport { rtt_ms: 12 };
    assert_eq!(
        serde_json::to_value(&report).unwrap(),
        serde_json::json!({"type": "latency_report", "rtt_ms": 12})
    );
    let pong = HostEvent::Pong { id: 1 };
    assert_eq!(
        serde_json::to_value(&pong).unwrap(),
        serde_json::json!({"type": "pong", "id": 1})
    );
    let host_name = HostEvent::HostName {
        name: "Studio Mac".into(),
    };
    assert_eq!(
        serde_json::to_value(&host_name).unwrap(),
        serde_json::json!({"type": "host_name", "name": "Studio Mac"})
    );
    assert_eq!(
        serde_json::from_str::<HostOut>(r#"{"reply":0,"view":{"type":"error","reason":"busy"}}"#)
            .unwrap(),
        HostOut::Update(Box::new(Update {
            reply: 0,
            view: peno_protocol::app::View::Error {
                reason: peno_protocol::app::Problem::Busy,
            },
        }))
    );
    for invalid in [
        r#"{"type":"ping"}"#,
        r#"{"type":"ping","id":1,"extra":true}"#,
        r#"{"type":"latency_report","rtt_ms":-1}"#,
        r#"{"type":"latency_report","rtt_ms":12.5}"#,
        r#"{"type":"latency_report","rtt_ms":12,"extra":true}"#,
        r#"{"type":"pong"}"#,
        r#"{"type":"pong","id":1,"extra":true}"#,
        r#"{"type":"host_name"}"#,
        r#"{"type":"host_name","name":5}"#,
        r#"{"type":"host_name","name":"Studio Mac","extra":true}"#,
    ] {
        assert!(
            serde_json::from_str::<HostFrame>(invalid).is_err(),
            "HostFrame accepted {invalid}"
        );
        assert!(
            serde_json::from_str::<HostOut>(invalid).is_err(),
            "HostOut accepted {invalid}"
        );
    }
}

#[test]
fn new_workspace_is_optional_and_omitted_when_none() {
    use peno_protocol::app::Command;
    let legacy: Query =
        serde_json::from_str(r#"{"id":1,"command":{"type":"new","agent":"codex"}}"#).unwrap();
    let Query { command, .. } = &legacy;
    assert!(matches!(
        command,
        Command::New {
            workspace: None,
            ..
        }
    ));
    let explicit_null: Query = serde_json::from_str(
        r#"{"id":1,"command":{"type":"new","agent":"codex","workspace":null}}"#,
    )
    .unwrap();
    assert_eq!(explicit_null, legacy);
    assert_eq!(
        serde_json::to_value(&legacy).unwrap(),
        serde_json::json!({"id":1,"command":{"type":"new","agent":"codex"}})
    );

    let targeted: Query =
        serde_json::from_str(r#"{"id":2,"command":{"type":"new","agent":"codex","workspace":2}}"#)
            .unwrap();
    assert!(matches!(
        &targeted.command,
        Command::New {
            workspace: Some(2),
            ..
        }
    ));
    assert_eq!(
        serde_json::to_value(&targeted).unwrap(),
        serde_json::json!({"id":2,"command":{"type":"new","agent":"codex","workspace":2}})
    );
}

#[test]
fn capabilities_default_latency_to_false_for_older_hosts() {
    let caps: peno_protocol::app::Capabilities = serde_json::from_str(
        r#"{"stop":true,"approvals":true,"allow_always":true,"queue":true,"controls":true,"manage":true}"#,
    )
    .unwrap();
    assert!(!caps.latency);
    assert!(!caps.device_name);
    let encoded = serde_json::to_value(caps).unwrap();
    assert!(encoded.get("latency").is_none());
    assert!(encoded.get("device_name").is_none());
    let enabled = peno_protocol::app::Capabilities {
        latency: true,
        device_name: true,
        ..Default::default()
    };
    assert_eq!(serde_json::to_value(enabled).unwrap()["latency"], true);
    assert_eq!(serde_json::to_value(enabled).unwrap()["device_name"], true);
}

#[test]
fn device_name_frame_round_trips_strictly() {
    use peno_protocol::app::{HostFrame, PhoneFrame};
    for (frame, expected) in [
        (
            PhoneFrame::SetDeviceName {
                name: Some("Work iPhone".into()),
            },
            serde_json::json!({"type": "set_device_name", "name": "Work iPhone"}),
        ),
        (
            PhoneFrame::SetDeviceName { name: None },
            serde_json::json!({"type": "set_device_name", "name": null}),
        ),
    ] {
        assert_eq!(serde_json::to_value(&frame).unwrap(), expected);
        assert_eq!(
            serde_json::from_value::<HostFrame>(expected).unwrap(),
            HostFrame::Phone(frame)
        );
    }
    for invalid in [
        r#"{"type":"set_device_name","name":5}"#,
        r#"{"type":"set_device_name","name":"x","extra":true}"#,
    ] {
        assert!(
            serde_json::from_str::<HostFrame>(invalid).is_err(),
            "HostFrame accepted {invalid}"
        );
    }
}

#[test]
fn queued_prompt_accepts_legacy_strings_and_rejects_bad_items() {
    use peno_protocol::app::QueuedPrompt;

    let legacy: QueuedPrompt = serde_json::from_str(r#""Then check the diff.""#).unwrap();
    assert_eq!(legacy.id, 0);
    assert_eq!(legacy.text, "Then check the diff.");
    assert_eq!(legacy.attachment_count, 0);

    let wire = serde_json::json!({"id": 3, "text": "Queued", "attachment_count": 2});
    let item: QueuedPrompt = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(serde_json::to_value(&item).unwrap(), wire);
    for invalid in [
        r#"{"id":1}"#,
        r#"{"id":1,"text":"ok","extra":true}"#,
        r#"{"id":1,"text":"ok","attachment_count":-1}"#,
    ] {
        assert!(
            serde_json::from_str::<QueuedPrompt>(invalid).is_err(),
            "QueuedPrompt accepted {invalid}"
        );
    }
}
