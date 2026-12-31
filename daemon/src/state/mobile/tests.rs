//! Mobile projection tests.

use super::attachments::stage_files;
use super::conversation::{Built, MESSAGE_OVERHEAD, build_message};
use super::*;
use crate::agent::reducer::{ToolItem, ToolStatus as DesktopToolStatus};
use crate::state::ItemData;
use peno_link::app::{Message, ToolStatus};

#[test]
fn slash_pages_include_local_commands_and_stay_within_the_wire_budget() {
    use crate::agent::events::SlashCommand;
    use crate::state::{
        ProviderKind,
        skills::{AgentSkill, SkillOrigin},
    };
    use peno_link::app::{MAX_FRAME_BYTES, SlashGroup, Update};

    let catalog: Vec<_> = (0..200)
        .map(|n| AgentSkill {
            name: format!("deploy-{n}"),
            description: "发布\"".repeat(80),
            origin: SkillOrigin::Workspace,
        })
        .collect();
    let mut offset = 0;
    loop {
        let view = view::slash_page(
            u64::MAX,
            ProviderKind::Codex,
            vec![SlashCommand {
                name: "review".into(),
                description: "Review changes".into(),
                kind: Default::default(),
            }],
            catalog.clone(),
            offset,
        );
        let update = Update {
            reply: u64::MAX,
            view,
        };
        assert!(serde_json::to_vec(&update).unwrap().len() <= MAX_FRAME_BYTES);
        let View::Skills {
            options, has_more, ..
        } = update.view
        else {
            panic!()
        };
        assert!(!options.is_empty());
        if offset == 0 {
            assert_eq!(options[0].token, "/help");
            assert_eq!(options[0].group, SlashGroup::Local);
        }
        offset += options.len();
        if !has_more {
            break;
        }
    }
    assert!(offset >= 204);
}

#[test]
fn uploads_are_ordered_verified_and_consumed_once() {
    use peno_link::app::{AttachmentMeta, PhoneFrame};
    let mut host = SharedWorkspace::new(1);
    host.open = Some(7);
    let meta = AttachmentMeta {
        id: 1,
        name: "note.txt".into(),
        mime: "text/plain".into(),
        size: 3,
        sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
    };
    let start = PhoneFrame::AttachmentStart {
        meta: meta.clone(),
        total: 1,
    };
    let chunk = |data: &str| PhoneFrame::AttachmentChunk {
        id: 1,
        index: 0,
        total: 1,
        data: data.into(),
    };
    let batch = std::slice::from_ref(&meta);
    assert!(host.receive_phone_frame(chunk("YWJj")).is_err());
    host.receive_phone_frame(start.clone()).unwrap();
    assert!(host.take_attachments(batch).is_err());
    host.receive_phone_frame(start.clone()).unwrap();
    host.receive_phone_frame(chunk("YWJk")).unwrap();
    assert!(host.take_attachments(batch).is_err());
    host.receive_phone_frame(start).unwrap();
    host.receive_phone_frame(chunk("YWJj")).unwrap();
    let (dir, files) = stage_files(host.take_attachments(batch).unwrap()).unwrap();
    assert!(host.take_attachments(batch).is_err());
    let path = files[0].path.as_ref().unwrap();
    assert_eq!(std::fs::read(path).unwrap(), b"abc");
    drop(dir);
    assert!(!path.exists());
}

#[test]
fn history_preview_respects_frame_budget() {
    let mut file = crate::agent::events::image_attachment(
        0,
        &crate::agent::events::ToolImage::new("image/jpeg", "/9j/2Q=="),
    );
    file.thumbnail = Some("/9j/2Q==".into());
    let item = ItemData::User {
        text: "Is this?".into(),
        attachments: vec![file],
    };
    for (budget, count) in [(MESSAGE_OVERHEAD + 20, 0), (1024, 1)] {
        let mut left = budget;
        let Built::Message(Message::User {
            text, thumbnails, ..
        }) = build_message(1, &item, &mut left, &mut false)
        else {
            panic!()
        };
        assert_eq!(text, "Is this?\n[Image]");
        assert_eq!(thumbnails.len(), count);
    }
}

#[test]
fn builds_structured_tool_messages() {
    let item = ItemData::Tool(ToolItem {
        tool_use_id: "tool_1".into(),
        name: "Bash".into(),
        input: serde_json::json!({"command": "cargo test"}),
        status: DesktopToolStatus::Done,
        result: Some("ok".into()),
        images: Vec::new(),
        is_error: false,
    });
    let mut remaining = 2_000;
    let mut truncated = false;
    let Built::Message(message) = build_message(4, &item, &mut remaining, &mut truncated) else {
        panic!("tool message was skipped");
    };
    assert!(matches!(
        message,
        Message::Tool {
            id: 5,
            status: ToolStatus::Done,
            ..
        }
    ));
    let Message::Tool {
        name,
        summary,
        output,
        ..
    } = message
    else {
        unreachable!();
    };
    assert_eq!(name, "Bash");
    assert_eq!(summary, "cargo test");
    assert_eq!(output.as_deref(), Some("ok"));
    assert!(!truncated);
}

#[test]
fn phone_formats_command_arrays_without_unrelated_arguments() {
    let item = ItemData::Tool(ToolItem {
        tool_use_id: "tool_2".into(),
        name: "exec_command".into(),
        input: serde_json::json!({"cmd": ["ls", "-la\n"], "extra": "not for display"}),
        status: DesktopToolStatus::Done,
        result: None,
        images: Vec::new(),
        is_error: false,
    });
    let Built::Message(Message::Tool { summary, .. }) =
        build_message(1, &item, &mut 2_000, &mut false)
    else {
        panic!("tool message was skipped");
    };
    assert_eq!(summary, "ls -la\n");
    assert_eq!(
        peno_chat_presentation::ProcessLabels { chinese: false }.tool(
            "exec_command",
            &summary,
            ToolStatus::Done,
        ),
        "Ran ls -la"
    );
}

#[test]
fn phone_receives_the_full_command_and_output_but_not_other_input_fields() {
    let command = format!("ls -la /{}\nprintf 'two  spaces'", "工作区/".repeat(50));
    let output = "\"ok\"\n".repeat(1_000);
    let item = ItemData::Tool(ToolItem {
        tool_use_id: "tool_3".into(),
        name: "Bash".into(),
        input: serde_json::json!({"command": command, "extra": "not for display"}),
        status: DesktopToolStatus::Done,
        result: Some(output.clone()),
        images: Vec::new(),
        is_error: false,
    });
    // A newer message has left room for only part of this action or output.
    // Neither case should consume the tool's ID before the next history page.
    let mut truncated = false;
    for mut left in [MESSAGE_OVERHEAD + 80, 1_000] {
        assert!(matches!(
            conversation::page_message(2, &item, &mut left, &mut truncated, false),
            Built::Full
        ));
        assert!(!truncated);
    }
    let mut remaining = 12_000;
    let Built::Message(message) =
        conversation::page_message(2, &item, &mut remaining, &mut truncated, true)
    else {
        panic!("tool message was skipped");
    };
    assert!(serde_json::to_vec(&message).unwrap().len() <= 12_000 - remaining);
    let Message::Tool {
        summary,
        output: result,
        ..
    } = message
    else {
        unreachable!()
    };
    assert_eq!(summary, command);
    assert_eq!(result.as_deref(), Some(output.as_str()));
    assert!(!truncated);
}

#[test]
fn clips_long_text_to_remaining_frame_budget() {
    let item = ItemData::Assistant {
        text: "x".repeat(400),
        streaming: false,
    };
    let mut remaining = 250;
    let mut truncated = false;
    let Built::Message(message) = build_message(0, &item, &mut remaining, &mut truncated) else {
        panic!("assistant message was skipped");
    };
    let Message::Assistant {
        id,
        text,
        streaming,
    } = message
    else {
        panic!("wrong message kind");
    };
    assert_eq!(id, 1);
    assert!(!streaming);
    assert_eq!(text.len(), 58);
    assert!(truncated);
    assert!(remaining < MESSAGE_OVERHEAD);
}

#[tokio::test(flavor = "current_thread")]
async fn phone_session_list_uses_cached_preview_without_reading_history() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let dir = tempfile::tempdir().unwrap();
            crate::compat::set_data_dir(None);
            let store = crate::state::Store::new();
            assert!(store.add_workspace(dir.path().to_path_buf()));
            let workspace = store.workspaces_signal().get_untracked()[0];
            let model = workspace
                .sessions
                .with_untracked(|sessions| sessions[0].model);
            model
                .meta
                .update(|meta| meta.last_message_preview = Some("Cached preview".into()));
            let view = view::sessions(store, workspace);
            let peno_link::app::View::Sessions { sessions, .. } = view else {
                panic!("expected sessions view");
            };
            assert_eq!(sessions[0].last_message.as_deref(), Some("Cached preview"));
        })
        .await;
}

#[tokio::test(flavor = "current_thread")]
async fn phone_allow_for_session_view_updates_permission_mode() {
    use crate::state::{PendingPermission, PermissionKind, PermissionMode};
    use peno_link::app::{Command, Decision, View};

    tokio::task::LocalSet::new()
        .run_until(async {
            let dir = tempfile::tempdir().unwrap();
            crate::compat::set_data_dir(None);
            let store = crate::state::Store::new();
            assert!(store.add_workspace(dir.path().to_path_buf()));
            let workspace = store.workspaces_signal().get_untracked()[0];
            let model = workspace
                .sessions
                .with_untracked(|sessions| sessions[0].model);
            model
                .meta
                .update(|meta| meta.permission_mode = PermissionMode::Ask);
            model.permission.set(Some(PendingPermission {
                request_id: "perm-1".into(),
                raw_id: None,
                tool_name: "Write".into(),
                summary: "note.txt".into(),
                input: serde_json::json!({}),
                tool_use_id: None,
                options: Vec::new(),
                permission_suggestions: vec![serde_json::json!({
                    "type": "setMode",
                    "mode": "acceptEdits",
                    "destination": "session"
                })],
                kind: PermissionKind::Approval,
                multi_select: false,
                header: None,
                question_index: 0,
                question_total: 0,
            }));
            let mut host = SharedWorkspace::new(workspace.id);
            host.open = Some(model.id);
            let view = host.dispatch(
                store,
                Command::Respond {
                    session: model.id,
                    request_id: "perm-1".into(),
                    decision: Decision::AllowAlways,
                },
            );
            let View::Conversation {
                interaction,
                controls,
                ..
            } = view
            else {
                panic!("expected conversation view");
            };
            assert!(interaction.is_none());
            assert_eq!(controls.permission_mode, "accept-edits");
            assert!(
                crate::i18n::chinese() || controls.permission_mode == "accept-edits",
                "phone controls expose the synced permission mode"
            );
        })
        .await;
}
