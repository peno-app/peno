//! Composer state and commands for the TSX composer shell. Rust still owns the
//! authoritative draft, suggestion menu, voice session and status strip.

use std::path::PathBuf;

use nsh_core::element::{computed, create_root, global};
use nsh_core::prelude::*;

use super::store;
use crate::agent::events::AttachmentKind;
use crate::i18n::{chinese, tr};
use crate::state::composer as draft_model;
use crate::state::skills;
use crate::state::workspace_drop::{
    FolderDropKind, FolderDropPreviewStyle, classify_folder_drop, folder_drop_preview_for,
    handle_message_box_drop, message_box_drop_label,
};
use crate::state::{
    FollowUpBehavior, PendingPermission, PermissionDecision, PermissionKind, SendMode,
    SessionStatus, SettingsTab, Store,
};

/// One choice in a question or approval prompt.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PermissionOptionView {
    /// Option id the daemon expects back.
    pub id: String,
    /// Label.
    pub name: String,
    /// Optional explanation.
    pub description: Option<String>,
    /// Rejects the request instead of answering it.
    pub reject: bool,
}

/// The pending approval or question shown above the composer.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PermissionPrompt {
    /// `approval` or `question`.
    pub kind: String,
    /// Stable key for the current prompt, used to reset multi-select choices.
    pub key: String,
    /// Localized heading.
    pub title: String,
    /// Localized context (workspace and, for questions, the agent).
    pub context: String,
    /// Provider tool name.
    pub tool_name: String,
    /// Detail shown for an approval request.
    pub detail: String,
    /// Short question heading, when provided.
    pub header: Option<String>,
    /// Question text, or the approval summary.
    pub summary: String,
    /// Zero-based question index.
    pub question_index: u32,
    /// Question count; 0 outside a question batch.
    pub question_total: u32,
    /// The question accepts several choices.
    pub multi_select: bool,
    /// Choices offered by the provider.
    pub options: Vec<PermissionOptionView>,
    /// A reject choice is already offered.
    pub has_reject: bool,
}

/// One queued follow-up shown above the composer.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct QueueItemView {
    /// Queue entry id.
    pub id: u64,
    /// Message text, trimmed.
    pub text: String,
    /// Localized attachment summary, empty when there are none.
    pub attachment_label: String,
    /// The entry is being steered into the running turn.
    pub steering: bool,
    /// The trimmed text is longer than two lines or 96 characters.
    pub is_long: bool,
}

/// The queued follow-up panel.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct QueueView {
    /// Entries in order, up to the expanded limit chosen by the UI.
    pub items: Vec<QueueItemView>,
    /// Total queued entries.
    pub total: u32,
    /// The queue paused after a stop.
    pub paused: bool,
    /// The active session is idle.
    pub idle: bool,
    /// Steering the running turn is offered.
    pub can_steer: bool,
    /// The composer is read-only.
    pub read_only: bool,
    /// Localized steering action label.
    pub steer_label: String,
    /// Localized steering explanation.
    pub steer_hint: String,
}

/// One row of the composer add menu picker.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct AddMenuItem {
    /// Primary label.
    pub label: String,
    /// Secondary description.
    pub detail: String,
    /// Group key when this row starts a group (`local`, `agent`, `skill`).
    pub group: Option<String>,
    /// Localized group heading.
    pub group_label: Option<String>,
    /// A skill row carries the skill mark.
    pub skill: bool,
}

/// State of the composer add menu.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct AddMenuState {
    /// The popover is open.
    pub open: bool,
    /// `root`, `skills` or `commands`.
    pub page: String,
    /// Picker search text.
    pub query: String,
    /// Number of available skills shown on the root row.
    pub skills_count: u32,
    /// Rows of the active picker page.
    pub items: Vec<AddMenuItem>,
    /// Empty-state message when the picker has no matches.
    pub empty: Option<String>,
}

/// One attachment chip in the composer.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ComposerAttachment {
    /// Attachment id.
    pub id: u64,
    /// File name.
    pub name: String,
    /// Localized size label.
    pub size: String,
    /// Image attachments can show a thumbnail.
    pub image: bool,
    /// Local preview path.
    pub preview: Option<String>,
}

/// The inline `/` or `@` suggestion menu above the input.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct TriggerMenuView {
    /// Rows in order.
    pub items: Vec<AddMenuItem>,
    /// Empty-state message when a picker has no matches.
    pub empty: Option<String>,
    /// Highlighted row.
    pub highlight: u32,
}

/// A file payload dropped or pasted into the composer.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct DroppedFile {
    /// File name.
    pub name: String,
    /// Media type.
    pub mime: String,
    /// Contents.
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ComposerState {
    /// A session is active.
    pub active: bool,
    /// The agent is unavailable or disabled for a finished session.
    pub read_only: bool,
    /// Current draft text.
    pub draft: String,
    /// Placeholder shown in the input.
    pub placeholder: String,
    /// Accessibility label of the input.
    pub input_label: String,
    /// Current transport action: `send`, `queue`, `steer` or `stop`.
    pub action: String,
    /// Transport button label.
    pub send_label: String,
    /// Transport button tooltip.
    pub send_tooltip: String,
    /// The send button is disabled (empty draft).
    pub send_disabled: bool,
    /// Permission approval bar is visible.
    pub permission_visible: bool,
    /// Queue panel is visible.
    pub queue_visible: bool,
    /// Voice notice banner is visible.
    pub voice_notice_visible: bool,
    /// A non-empty error notice.
    pub notice: Option<String>,
    /// The model/agent picker was requested by `/model`.
    pub picker_open: bool,
    /// Provider name shown on the read-only card.
    pub read_only_name: String,
    /// Pending approval or question above the composer.
    pub permission: Option<PermissionPrompt>,
    /// Queued follow-ups, when any are waiting.
    pub queue: Option<QueueView>,
    /// Voice input is active.
    pub voice_active: bool,
    /// The microphone is listening.
    pub voice_listening: bool,
    /// Voice input needs attention.
    pub voice_notice: Option<String>,
    /// Microphone permission was denied.
    pub voice_permission_denied: bool,
    /// Attached files and pasted images.
    pub attachments: Vec<ComposerAttachment>,
    /// Inline trigger suggestion menu.
    pub trigger: Option<TriggerMenuView>,
    /// Increments when the input should take focus and select `focus_caret`.
    pub focus_generation: u32,
    /// Caret (UTF-16) for the latest focus request.
    pub focus_caret: u32,
    /// Files are being dragged over the message box.
    pub drop_active: bool,
    /// Folder drop preview label on the message box.
    pub drop_label: Option<String>,
}

impl ComposerState {
    fn empty() -> Self {
        Self {
            active: false,
            read_only: false,
            draft: String::new(),
            placeholder: String::new(),
            input_label: String::new(),
            action: "send".to_owned(),
            send_label: String::new(),
            send_tooltip: String::new(),
            send_disabled: true,
            permission_visible: false,
            queue_visible: false,
            voice_notice_visible: false,
            notice: None,
            picker_open: false,
            read_only_name: String::new(),
            permission: None,
            queue: None,
            voice_active: false,
            voice_listening: false,
            voice_notice: None,
            voice_permission_denied: false,
            attachments: Vec::new(),
            trigger: None,
            focus_generation: 0,
            focus_caret: 0,
            drop_active: false,
            drop_label: None,
        }
    }
}

#[derive(Clone, Copy)]
struct ComposerSignals {
    notice: Signal<Option<String>>,
    picker_open: Signal<bool>,
    highlight: Signal<usize>,
    dismissed: Signal<bool>,
    drag_active: Signal<bool>,
    add_open: Signal<bool>,
    add_page: Signal<String>,
    add_query: Signal<String>,
}

fn signals() -> ComposerSignals {
    let slot = global::<Option<ComposerSignals>>();
    if let Some(existing) = slot.get_untracked() {
        return existing;
    }
    let (_, created) = create_root(|| {
        let signals = ComposerSignals {
            notice: signal(None),
            picker_open: signal(false),
            highlight: signal(0),
            dismissed: signal(false),
            drag_active: signal(false),
            add_open: signal(false),
            add_page: signal(String::from("root")),
            add_query: signal(String::new()),
        };
        // Draft title previews and debounced daemon writes used to live in the
        // Rust composer wrapper; keep them alive for the TSX composer shell.
        let store_ref = store();
        let last_session = std::cell::Cell::new(None::<u64>);
        effect(move || {
            let Some(session) = store_ref.active_session() else {
                if let Some(previous) = last_session.take() {
                    store_ref.flush_draft_sync(previous);
                }
                return;
            };
            let id = session.id;
            if let Some(previous) = last_session.replace(Some(id))
                && previous != id
            {
                store_ref.flush_draft_sync(previous);
            }
            let _ = session.draft.get();
            store_ref.sync_draft_title(id);
        });
        signals
    });
    slot.set(Some(created));
    created
}

pub fn notice_signal() -> Signal<Option<String>> {
    signals().notice
}

pub fn picker_open_signal() -> Signal<bool> {
    signals().picker_open
}

pub fn highlight_signal() -> Signal<usize> {
    signals().highlight
}

pub fn dismissed_signal() -> Signal<bool> {
    signals().dismissed
}

fn send_action(store: Store) -> &'static str {
    let Some(session) = store.active_session() else {
        return "send";
    };
    if session.meta.with(|meta| meta.status) == SessionStatus::Idle {
        return "send";
    }
    if store.follow_up_behavior_signal().get() == FollowUpBehavior::Steer && session.can_steer.get()
    {
        "steer"
    } else {
        "queue"
    }
}

pub fn placeholder(store: Store) -> String {
    let Some(session) = store.active_session() else {
        return String::new();
    };
    let meta = session.meta.get();
    let name = meta.provider.display_name();
    match meta.status {
        SessionStatus::WaitingPermission => {
            tr("Reply after reviewing this request…", "审核请求后再回复…").to_owned()
        }
        SessionStatus::Running if !session.queue.with(Vec::is_empty) => {
            tr("Add another follow-up…", "继续添加后续消息…").to_owned()
        }
        SessionStatus::Running => {
            if chinese() {
                format!("在 {name} 工作时添加后续消息…")
            } else {
                format!("Add a follow-up while {name} works…")
            }
        }
        SessionStatus::Idle => {
            if let Some(id) = meta.bot_id
                && let Some(bot) = store
                    .bots_signal()
                    .with(|bots| bots.iter().find(|b| b.id == id).map(|b| b.name.clone()))
            {
                if chinese() {
                    format!("向 {bot} 提问…")
                } else {
                    format!("Ask {bot} about this workspace…")
                }
            } else if meta.draft {
                if chinese() {
                    format!("向 {name} 描述任务…")
                } else {
                    format!("Describe a task for {name}…")
                }
            } else if chinese() {
                format!("向 {name} 发送消息…")
            } else {
                format!("Message {name}…")
            }
        }
    }
}

fn with_session(command: impl FnOnce(Store, crate::state::SessionModel)) {
    let store = store();
    if let Some(session) = store.active_session() {
        command(store, session);
    }
}

fn permission_prompt(store: Store, pending: &PendingPermission) -> PermissionPrompt {
    let provider = store
        .active_session()
        .map(|session| session.meta.with(|meta| meta.provider))
        .map(|provider| provider.display_name())
        .unwrap_or_default();
    let workspace = store
        .active_workspace()
        .map(|workspace| crate::ui::workspace_display_name(&workspace))
        .unwrap_or_default();
    let question = pending.kind == PermissionKind::Question;
    let options = pending
        .options
        .iter()
        .map(|option| PermissionOptionView {
            id: option.option_id.clone(),
            name: option.name.clone(),
            description: option.description.clone(),
            reject: option.kind.starts_with("reject") || option.kind == "deny",
        })
        .collect::<Vec<_>>();
    let has_reject = options.iter().any(|option| option.reject);
    let (title, context, detail, summary) = if question {
        (
            tr("Agent question", "智能体提问").to_owned(),
            format!("{provider} · {workspace}"),
            String::new(),
            pending.summary.clone(),
        )
    } else {
        let action = crate::state::tool_action_text(&pending.tool_name, &pending.input);
        let detail = if action.is_empty() {
            pending.summary.clone()
        } else {
            action.into_owned()
        };
        let title = if peno_chat_presentation::tool_action(&pending.tool_name)
            == peno_chat_presentation::ToolAction::Run
        {
            if chinese() {
                format!("允许 {provider} 运行此命令吗？")
            } else {
                format!("Allow {provider} to run this command?")
            }
        } else if chinese() {
            format!("允许 {provider} 使用 {} 吗？", pending.tool_name)
        } else {
            format!("Allow {provider} to use {}?", pending.tool_name)
        };
        (title, workspace, detail.clone(), pending.summary.clone())
    };
    PermissionPrompt {
        kind: if question { "question" } else { "approval" }.to_owned(),
        key: format!(
            "{}:{}:{}",
            pending.request_id, pending.question_index, pending.summary
        ),
        title,
        context,
        tool_name: pending.tool_name.clone(),
        detail,
        header: pending
            .header
            .clone()
            .filter(|header| !header.trim().is_empty()),
        summary,
        question_index: pending.question_index as u32,
        question_total: pending.question_total as u32,
        multi_select: pending.multi_select,
        options,
        has_reject,
    }
}

use crate::state::{FallbackReason, SendOutcome};

pub(crate) fn outcome_notice(outcome: &SendOutcome) -> Option<String> {
    let text = match outcome {
        SendOutcome::QueuedFallback { reason, .. } => match reason {
            FallbackReason::WaitingPermission => tr(
                "You can't steer while an approval is pending; queued instead.",
                "等待审批时无法中途插入，已改为排队。",
            ),
            FallbackReason::SlashCommand => tr(
                "Commands can't be steered mid-turn; queued instead.",
                "命令不支持中途插入，已改为排队。",
            ),
            FallbackReason::SteerRefused => tr(
                "Steering wasn't accepted; queued instead.",
                "中途插入未被接受，已改为排队。",
            ),
            FallbackReason::SteerUnsupported | FallbackReason::SteerPending => tr(
                "Steer isn't available right now; queued instead.",
                "当前无法中途插入，已改为排队。",
            ),
        },
        SendOutcome::QueueFull => tr(
            "Queue is full (8). Wait for the next turn or remove a queued message.",
            "队列已满（最多 8 条）。请等待下一回合或先移除一条。",
        ),
        SendOutcome::Rejected { reason } => match reason.as_str() {
            "empty" => String::new(),
            "blocked" => tr(
                "This session can't accept messages right now.",
                "当前会话暂时无法发送消息。",
            ),
            _ => tr("The message wasn't sent.", "消息未发送。"),
        },
        _ => return None,
    };
    if text.is_empty() { None } else { Some(text) }
}

fn queue_item_text(
    id: u64,
    text: &str,
    attachments: &[crate::agent::events::MessageAttachment],
    steering: bool,
) -> QueueItemView {
    let body = text.trim();
    let names = attachments
        .iter()
        .map(|attachment| attachment.name.as_str())
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let count = attachments.len();
    let attachment_label = if count == 0 {
        String::new()
    } else if chinese() {
        if names.is_empty() {
            format!("{count} 个附件")
        } else {
            format!("{count} 个附件 · {names}")
        }
    } else if count == 1 {
        if names.is_empty() {
            "1 attachment".to_owned()
        } else {
            format!("1 attachment · {names}")
        }
    } else if names.is_empty() {
        format!("{count} attachments")
    } else {
        format!("{count} attachments · {names}")
    };
    QueueItemView {
        id,
        text: body.to_owned(),
        attachment_label,
        steering,
        is_long: body.chars().count() > 96 || body.lines().count() > 2,
    }
}

fn queue_view(session: crate::state::SessionModel, read_only: bool) -> Option<QueueView> {
    let queued = session.queue.get();
    if queued.is_empty() && !session.queue_paused.get() {
        return None;
    }
    let meta = session.meta.get();
    let provider = meta.provider;
    let steering = session.steering_id.get();
    let items = queued
        .iter()
        .map(|item| {
            let steering_now = steering == Some(item.id);
            queue_item_text(item.id, &item.text, &item.attachments, steering_now)
        })
        .collect::<Vec<_>>();
    Some(QueueView {
        total: queued.len() as u32,
        items,
        paused: session.queue_paused.get(),
        idle: meta.status == SessionStatus::Idle,
        can_steer: session.can_steer.get(),
        read_only,
        steer_label: if provider == crate::agent::provider::ProviderKind::Claude {
            tr("Interrupt & steer", "中断并插入").to_owned()
        } else {
            tr("Steer now", "立即插入").to_owned()
        },
        steer_hint: if provider == crate::agent::provider::ProviderKind::Claude {
            tr(
                "Interrupts the current reply and starts a new turn with this message.",
                "中断当前回复，并用这条消息开始新一轮。",
            )
            .to_owned()
        } else {
            tr(
                "Injects this message into the running turn.",
                "把这条消息插入当前回合。",
            )
            .to_owned()
        },
    })
}

fn add_menu_state(
    store: Store,
    session: crate::state::SessionModel,
    page: &str,
    query: &str,
) -> AddMenuState {
    use crate::ui::composer::suggestions::{
        COMMAND_RESULT_LIMIT, SKILL_RESULT_LIMIT, Suggestion, command_suggestions,
        composer_catalog_snapshot, skill_suggestions,
    };
    let provider = session.meta.with(|meta| meta.provider);
    let skills_count = if page == "root" {
        composer_catalog_snapshot(store, session).skills.len() as u32
    } else {
        0
    };
    let suggestions = match page {
        "skills" => skill_suggestions(store, session, query, true, SKILL_RESULT_LIMIT),
        "commands" => command_suggestions(store, session, query, COMMAND_RESULT_LIMIT),
        _ => Vec::new(),
    };
    let mut last_group: Option<String> = None;
    let mut items = Vec::new();
    for item in &suggestions {
        let (label, detail) = match item {
            Suggestion::Command {
                name,
                description,
                local,
            } => (
                format!("/{name}"),
                if *local {
                    format!("{description} · {}", tr("local", "本地"))
                } else {
                    description.clone()
                },
            ),
            Suggestion::Skill { name, description } => {
                (skills::skill_token(provider, name), description.clone())
            }
            Suggestion::Mention(_) => (String::new(), String::new()),
        };
        let (group, group_label) = if page == "commands" {
            match item.group() {
                Some(group) => {
                    let key = group.key().to_owned();
                    let label = if last_group.as_deref() == Some(key.as_str()) {
                        None
                    } else {
                        let (en, zh) = group.label();
                        last_group = Some(key.clone());
                        Some(tr(en, zh).to_owned())
                    };
                    (Some(key), label)
                }
                None => (None, None),
            }
        } else {
            (None, None)
        };
        items.push(AddMenuItem {
            label,
            detail,
            group,
            group_label,
            skill: matches!(item, Suggestion::Skill { .. }),
        });
    }
    let empty = if suggestions.is_empty() && page != "root" {
        Some(if page == "skills" {
            if query.is_empty() {
                tr("No skills available", "暂无可用技能").to_owned()
            } else {
                tr("No matching skills", "没有匹配的技能").to_owned()
            }
        } else {
            tr("No matching commands", "没有匹配的命令").to_owned()
        })
    } else {
        None
    };
    AddMenuState {
        open: true,
        page: page.to_owned(),
        query: query.to_owned(),
        skills_count,
        items,
        empty,
    }
}

fn pick_add_attachments(store: Store) {
    let notice = signals().notice;
    store.owner_handle().run(|| {
        spawn(async move {
            match file_dialog()
                .title(tr("Attach Files", "添加文件"))
                .open_files()
                .await
            {
                Ok(paths) => {
                    let workspace = store
                        .active_workspace()
                        .map(|workspace| PathBuf::from(workspace.path.get_untracked().as_ref()))
                        .unwrap_or_default();
                    let Some(session) = store.active_session() else {
                        return;
                    };
                    let draft_sig = session.draft;
                    let mut errors = Vec::new();
                    draft_sig.update(|draft| {
                        for path in paths {
                            if let Err(error) = draft_model::add_path(draft, &workspace, &path) {
                                errors.push(error);
                            }
                        }
                    });
                    if !errors.is_empty() {
                        notice.set(Some(errors.join(" ")));
                    }
                }
                Err(error) => {
                    notice.set(Some(if chinese() {
                        format!("无法打开文件选择器：{error}")
                    } else {
                        format!("Couldn't open the file picker: {error}")
                    }));
                }
            }
        });
    });
}

fn message_box_folder_kind(store: Store) -> Option<FolderDropKind> {
    store
        .folder_drop_preview_signal()
        .get()
        .and_then(|preview| {
            if preview.style == FolderDropPreviewStyle::MessageBox {
                Some(preview.kind)
            } else {
                None
            }
        })
}

fn attachment_views(session: crate::state::SessionModel) -> Vec<ComposerAttachment> {
    session.draft.with(|draft| {
        draft
            .attachments
            .iter()
            .map(|attachment| ComposerAttachment {
                id: attachment.id,
                name: attachment.name.clone(),
                size: draft_model::format_size(attachment.size),
                image: attachment.kind == AttachmentKind::Image,
                preview: attachment.preview_uri(),
            })
            .collect()
    })
}

fn trigger_menu_state(
    store: Store,
    session: crate::state::SessionModel,
    signals: &ComposerSignals,
) -> Option<TriggerMenuView> {
    use crate::ui::composer::suggestions::{Suggestion, suggestion_items};
    if signals.dismissed.get() {
        return None;
    }
    let draft = session.draft.get();
    let trigger = draft_model::detect_trigger(&draft.text, draft.caret)?;
    let provider = session.meta.with(|meta| meta.provider);
    let items = suggestion_items(store, session, &trigger);
    if items.is_empty() {
        let show_empty = match trigger.kind {
            draft_model::TriggerKind::Slash => !trigger.query.is_empty(),
            draft_model::TriggerKind::Skill => {
                provider == crate::agent::provider::ProviderKind::Codex && !trigger.query.is_empty()
            }
            draft_model::TriggerKind::Mention => false,
        };
        if !show_empty {
            return None;
        }
        let message = if trigger.kind == draft_model::TriggerKind::Skill {
            tr("No matching skills", "没有匹配的技能")
        } else {
            tr("No matching commands", "没有匹配的命令")
        };
        return Some(TriggerMenuView {
            items: Vec::new(),
            empty: Some(message.to_owned()),
            highlight: 0,
        });
    }
    let grouped = trigger.kind != draft_model::TriggerKind::Mention;
    let mut last_group: Option<String> = None;
    let mut rows = Vec::new();
    for item in &items {
        let (label, detail) = match item {
            Suggestion::Mention(path) => (draft_model::format_mention(path), String::new()),
            Suggestion::Command {
                name,
                description,
                local,
            } => (
                format!("/{name}"),
                if *local {
                    format!("{description} · {}", tr("local", "本地"))
                } else {
                    description.clone()
                },
            ),
            Suggestion::Skill { name, description } => {
                (skills::skill_token(provider, name), description.clone())
            }
        };
        let (group, group_label) = if grouped {
            match item.group() {
                Some(group) => {
                    let key = group.key().to_owned();
                    let group_label = if last_group.as_deref() == Some(key.as_str()) {
                        None
                    } else {
                        let (en, zh) = group.label();
                        last_group = Some(key.clone());
                        Some(tr(en, zh).to_owned())
                    };
                    (Some(key), group_label)
                }
                None => (None, None),
            }
        } else {
            (None, None)
        };
        rows.push(AddMenuItem {
            label,
            detail,
            group,
            group_label,
            skill: matches!(item, Suggestion::Skill { .. }),
        });
    }
    let highlight = signals.highlight.get().min(rows.len() - 1) as u32;
    Some(TriggerMenuView {
        items: rows,
        empty: None,
        highlight,
    })
}

fn apply_draft_text(store: Store, session: crate::state::SessionModel, text: String) {
    let voice = store.voice_control();
    if voice.active.get_untracked() && text != session.draft.get_untracked().text {
        let caret = text.encode_utf16().count() as u32;
        voice.on_manual_edit(&text, caret);
    }
    session.draft.update(|draft| {
        let old_len = draft.text.encode_utf16().count() as u32;
        let new_len = text.encode_utf16().count() as u32;
        let was_at_end = draft.caret >= old_len;
        draft.text = text.clone();
        if was_at_end && new_len >= old_len {
            draft.caret = new_len;
        } else {
            draft.caret = draft.caret.min(new_len);
        }
        let leading = crate::state::composer::leading_token(&draft.text).to_owned();
        if draft
            .picked_skill
            .as_deref()
            .is_some_and(|token| token != leading)
        {
            draft.picked_skill = None;
        }
    });
    signals().dismissed.set(false);
    signals().highlight.set(0);
    signals().notice.set(None);
}

/// Composer shell state and commands.
#[module]
pub struct Composer;

#[module]
impl Composer {
    /// The composer's reactive presentation state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<ComposerState> {
        let store = store();
        let signals = signals();
        computed(move || {
            let Some(session) = store.active_session() else {
                return ComposerState::empty();
            };
            let meta = session.meta.get();
            let draft = session.draft.with(|d| d.text.clone());
            let status = meta.status;
            let action = if status != SessionStatus::Idle && draft.is_empty() {
                "stop"
            } else {
                send_action(store)
            };
            let (send_label, send_tooltip) = match action {
                "stop" => (
                    tr("Stop", "停止").to_owned(),
                    tr("Stop the current turn", "停止当前回合").to_owned(),
                ),
                "queue" => (
                    tr("Queue", "排队").to_owned(),
                    tr(
                        "Queue for after the current turn",
                        "排队，当前回合结束后发送",
                    )
                    .to_owned(),
                ),
                "steer" => (
                    tr("Steer", "插入").to_owned(),
                    if meta.provider == crate::agent::provider::ProviderKind::Claude {
                        tr(
                            "Interrupt the current reply and steer",
                            "中断当前回复并插入这条消息",
                        )
                        .to_owned()
                    } else {
                        tr("Steer the running turn", "插入当前回合").to_owned()
                    },
                ),
                _ => (
                    tr("Send", "发送").to_owned(),
                    tr("Send message", "发送消息").to_owned(),
                ),
            };
            let read_only = meta.started
                && status == SessionStatus::Idle
                && store.agents_signal().with(|agents| {
                    agents
                        .iter()
                        .find(|agent| agent.kind == meta.provider)
                        .is_some_and(|agent| !store.is_status_selectable(agent))
                });
            ComposerState {
                active: true,
                read_only,
                draft: draft.clone(),
                placeholder: placeholder(store),
                input_label: if chinese() {
                    format!("向 {} 发送消息", meta.provider.display_name())
                } else {
                    format!("Message {}", meta.provider.display_name())
                },
                action: action.to_owned(),
                send_label,
                send_tooltip,
                send_disabled: draft.is_empty() && action != "stop",
                permission_visible: session.permission.with(Option::is_some),
                queue_visible: !session.queue.with(Vec::is_empty) || session.queue_paused.get(),
                voice_notice_visible: store.voice_control().notice.with(Option::is_some),
                notice: signals.notice.get(),
                picker_open: signals.picker_open.get(),
                read_only_name: if read_only {
                    meta.provider.display_name().to_owned()
                } else {
                    String::new()
                },
                permission: session
                    .permission
                    .with(|pending| pending.as_ref().map(|p| permission_prompt(store, p))),
                queue: queue_view(session, read_only),
                voice_active: store.voice_control().active.get(),
                voice_listening: store.voice_control().listening.get(),
                voice_notice: store.voice_control().notice.get(),
                voice_permission_denied: store.voice_control().permission_denied.get(),
                attachments: attachment_views(session),
                trigger: trigger_menu_state(store, session, &signals),
                focus_generation: store
                    .composer_focus_request_signal()
                    .get()
                    .map(|(generation, _)| generation as u32)
                    .unwrap_or(0),
                focus_caret: store
                    .composer_focus_request_signal()
                    .get()
                    .map(|(_, caret)| caret)
                    .unwrap_or(0),
                drop_active: signals.drag_active.get(),
                drop_label: message_box_folder_kind(store)
                    .map(|kind| message_box_drop_label(&kind)),
            }
        })
    }

    /// Replaces the draft text and caret, preserving suggestion state.
    pub fn set_draft(text: String, _cx: &mut ModuleCx) {
        with_session(|store, session| apply_draft_text(store, session, text));
    }

    /// Replaces the draft text and submits it in one step.
    pub fn submit_text(text: String, _cx: &mut ModuleCx) {
        with_session(|store, session| apply_draft_text(store, session, text));
        crate::ui::composer::submit_from_tsx();
    }

    /// Updates the caret position after a selection change.
    pub fn set_caret(caret: u32, _cx: &mut ModuleCx) {
        with_session(|_store, session| {
            session.draft.update(|draft| {
                let len = draft.text.encode_utf16().count() as u32;
                draft.caret = caret.min(len);
            });
            signals().highlight.set(0);
        });
    }

    /// Focuses the composer input at its current caret.
    pub fn focus_input(_cx: &mut ModuleCx) {
        with_session(|store, session| {
            let caret = session.draft.with(|draft| draft.caret);
            store.request_composer_focus(caret);
        });
    }

    /// Submits the current draft, resolving slash commands and suggestions.
    pub fn submit(_cx: &mut ModuleCx) {
        crate::ui::composer::submit_from_tsx();
    }

    /// Submits with an explicit follow-up mode (`steer` or `queue`).
    pub fn submit_with_mode(mode: String, _cx: &mut ModuleCx) {
        let mode = match mode.as_str() {
            "steer" => Some(SendMode::Steer),
            "queue" => Some(SendMode::Queue),
            _ => None,
        };
        crate::ui::composer::submit_mode_from_tsx(mode);
    }

    /// Stops the running turn.
    pub fn stop(_cx: &mut ModuleCx) {
        let store = store();
        store.voice_control().stop_internal();
        store.stop_active();
    }

    /// Clears the transient error notice.
    pub fn clear_notice(_cx: &mut ModuleCx) {
        signals().notice.set(None);
    }

    /// Answers the pending approval or question.
    pub fn respond_permission(decision: String, options: Vec<String>, _cx: &mut ModuleCx) {
        let decision = match decision.as_str() {
            "deny" => PermissionDecision::Deny,
            "allow-session" => PermissionDecision::AllowAlways,
            "allow-once" => PermissionDecision::AllowOnce,
            "select" => PermissionDecision::Select(options),
            _ => return,
        };
        with_session(|store, session| store.respond_permission(session.id, decision));
    }

    /// The add menu state and picker rows.
    pub fn add_menu_state(_cx: &mut ModuleCx) -> Memo<AddMenuState> {
        let store = store();
        let signals = signals();
        computed(move || {
            if !signals.add_open.get() {
                return AddMenuState {
                    open: false,
                    page: "root".to_owned(),
                    query: String::new(),
                    skills_count: 0,
                    items: Vec::new(),
                    empty: None,
                };
            }
            let Some(session) = store.active_session() else {
                return AddMenuState {
                    open: false,
                    page: "root".to_owned(),
                    query: String::new(),
                    skills_count: 0,
                    items: Vec::new(),
                    empty: None,
                };
            };
            let page = signals.add_page.get();
            let query = signals.add_query.get();
            add_menu_state(store, session, &page, &query)
        })
    }

    /// Opens or closes the add menu; opening resets it to the root page.
    pub fn set_add_menu_open(open: bool, _cx: &mut ModuleCx) {
        let signals = signals();
        if open {
            signals.add_page.set("root".to_owned());
            signals.add_query.set(String::new());
        }
        signals.add_open.set(open);
    }

    /// Navigates to a picker page (`root`, `skills` or `commands`).
    pub fn set_add_menu_page(page: String, _cx: &mut ModuleCx) {
        let signals = signals();
        signals.add_query.set(String::new());
        signals.add_page.set(page);
    }

    /// Filters the active add menu picker.
    pub fn set_add_menu_query(query: String, _cx: &mut ModuleCx) {
        signals().add_query.set(query);
    }

    /// Activates a root add menu row: files, skills or commands.
    pub fn activate_add_menu(index: u32, _cx: &mut ModuleCx) {
        match index {
            0 => {
                let store = store();
                signals().add_open.set(false);
                pick_add_attachments(store);
            }
            1 => Self::set_add_menu_page("skills".to_owned(), _cx),
            _ => Self::set_add_menu_page("commands".to_owned(), _cx),
        }
    }

    /// Inserts the indexed picker row into the draft and focuses the input.
    pub fn pick_add_menu(index: u32, _cx: &mut ModuleCx) {
        let store = store();
        let signals = signals();
        let Some(session) = store.active_session() else {
            return;
        };
        let page = signals.add_page.get_untracked();
        let query = signals.add_query.get_untracked();
        let model = add_menu_state(store, session, &page, &query);
        let Some(_) = model.items.get(index as usize) else {
            return;
        };
        use crate::ui::composer::suggestions::{
            COMMAND_RESULT_LIMIT, SKILL_RESULT_LIMIT, command_suggestions, skill_suggestions,
        };
        let suggestions = match page.as_str() {
            "skills" => skill_suggestions(store, session, &query, true, SKILL_RESULT_LIMIT),
            "commands" => command_suggestions(store, session, &query, COMMAND_RESULT_LIMIT),
            _ => Vec::new(),
        };
        let Some(item) = suggestions.get(index as usize) else {
            return;
        };
        let provider = session.meta.with(|meta| meta.provider);
        crate::ui::composer::suggestions::apply_add_suggestion(session.draft, provider, item);
        signals.add_open.set(false);
        store.owner_handle().run(|| {
            spawn(async move {
                next_frame().await;
                store.request_composer_focus(session.draft.with(|draft| draft.caret));
            });
        });
    }

    /// Moves the inline trigger suggestion highlight up or down.
    pub fn move_trigger(down: bool, _cx: &mut ModuleCx) {
        let store = store();
        let signals = signals();
        let Some(session) = store.active_session() else {
            return;
        };
        let Some(menu) = trigger_menu_state(store, session, &signals) else {
            return;
        };
        let count = menu.items.len();
        if count == 0 {
            return;
        }
        signals.highlight.update(|index| {
            let current = (*index).min(count - 1);
            *index = if down {
                (current + 1) % count
            } else if current == 0 {
                count - 1
            } else {
                current - 1
            };
        });
    }

    /// Applies the indexed inline trigger suggestion to the draft.
    pub fn pick_trigger(index: u32, _cx: &mut ModuleCx) {
        let store = store();
        let signals = signals();
        let Some(session) = store.active_session() else {
            return;
        };
        let draft = session.draft.get_untracked();
        let Some(trigger) = draft_model::detect_trigger(&draft.text, draft.caret) else {
            return;
        };
        let items = crate::ui::composer::suggestions::suggestion_items(store, session, &trigger);
        let Some(item) = items.get(index as usize).cloned() else {
            return;
        };
        let provider = session.meta.with(|meta| meta.provider);
        crate::ui::composer::suggestions::apply_selected_suggestion(
            session.draft,
            provider,
            &item,
            &trigger,
        );
        signals.dismissed.set(false);
    }

    /// Hides the inline suggestion menu until the draft changes.
    pub fn dismiss_trigger(_cx: &mut ModuleCx) {
        signals().dismissed.set(true);
    }

    /// Submits the draft with the follow-up mode opposite the preference.
    pub fn submit_opposite_mode(_cx: &mut ModuleCx) {
        let store = store();
        let Some(session) = store.active_session() else {
            return;
        };
        if session.meta.with(|meta| meta.status) == SessionStatus::Idle
            || session.draft.with(draft_model::ComposerDraft::is_empty)
        {
            return;
        }
        let mode = match store.follow_up_behavior_signal().get_untracked() {
            FollowUpBehavior::Queue => SendMode::Steer,
            FollowUpBehavior::Steer => SendMode::Queue,
        };
        crate::ui::composer::submit_mode_from_tsx(Some(mode));
    }

    /// Promotes the first queued follow-up to steer the running turn.
    pub fn promote_first_queued(_cx: &mut ModuleCx) {
        let store = store();
        let Some(session) = store.active_session() else {
            return;
        };
        if !session.draft.with(draft_model::ComposerDraft::is_empty)
            || session.meta.with(|meta| meta.status) == SessionStatus::Idle
            || !session.can_steer.get_untracked()
        {
            return;
        }
        let Some(id) = session
            .queue
            .with(|items| items.first().map(|item| item.id))
        else {
            return;
        };
        let notice = signals().notice;
        store.owner_handle().run(|| {
            spawn(async move {
                let outcome = store.promote_queued(session.id, id).await;
                notice.try_set(outcome_notice(&outcome));
            });
        });
    }

    /// Removes one attachment from the draft.
    pub fn remove_attachment(id: u64, _cx: &mut ModuleCx) {
        with_session(|_store, session| {
            session.draft.update(|draft| draft.remove_attachment(id));
        });
    }

    /// Opens an image attachment in the full-window viewer.
    pub fn preview_attachment(id: u64, _cx: &mut ModuleCx) {
        let store = store();
        let Some(session) = store.active_session() else {
            return;
        };
        let draft = session.draft.get_untracked();
        if let Some(attachment) = draft.attachments.iter().find(|item| item.id == id)
            && let Some(uri) = attachment.preview_uri()
        {
            store.open_image_preview(uri, attachment.name.clone());
        }
    }

    /// Handles files dragged over the message box.
    pub fn drag_enter(uris: Vec<String>, links: Vec<String>, _cx: &mut ModuleCx) {
        let store = store();
        let signals = signals();
        let kind = classify_folder_drop(&uris, &links, false);
        if store.folder_drop_blocked() {
            signals.drag_active.set(false);
            store.clear_folder_drop_preview();
        } else if matches!(
            kind,
            FolderDropKind::Workspace(_) | FolderDropKind::MultipleDirs | FolderDropKind::Mixed
        ) {
            signals.drag_active.set(false);
            store.set_folder_drop_preview(folder_drop_preview_for(
                kind,
                FolderDropPreviewStyle::MessageBox,
            ));
        } else {
            store.set_folder_drop_preview(None);
            signals.drag_active.set(true);
        }
    }

    /// Handles the drag leaving the message box.
    pub fn drag_leave(_cx: &mut ModuleCx) {
        signals().drag_active.set(false);
        store().schedule_folder_drop_leave();
    }

    /// Handles files dropped on the message box.
    pub fn drop_files(
        uris: Vec<String>,
        links: Vec<String>,
        has_files: bool,
        files: Vec<DroppedFile>,
        too_large: Vec<String>,
        _cx: &mut ModuleCx,
    ) {
        let store = store();
        let signals = signals();
        signals.drag_active.set(false);
        store.clear_folder_drop_preview();
        if store.folder_drop_blocked() {
            return;
        }
        let kind = classify_folder_drop(&uris, &links, has_files || !files.is_empty());
        if matches!(
            kind,
            FolderDropKind::Workspace(_) | FolderDropKind::MultipleDirs | FolderDropKind::Mixed
        ) {
            handle_message_box_drop(store, kind);
            return;
        }
        let Some(session) = store.active_session() else {
            return;
        };
        let workspace = store
            .active_workspace()
            .map(|workspace| PathBuf::from(workspace.path.get_untracked().as_ref()))
            .unwrap_or_default();
        let mut errors = Vec::new();
        session.draft.update(|draft| {
            for uri in &uris {
                if let Err(error) = draft_model::add_uri(draft, &workspace, uri) {
                    errors.push(error);
                }
            }
            for file in &files {
                if let Err(error) =
                    draft_model::add_bytes(draft, &file.name, &file.mime, file.data.clone())
                {
                    errors.push(error);
                }
            }
            for name in &too_large {
                errors.push(if chinese() {
                    format!("{name} 过大，无法附加。")
                } else {
                    format!("{name} is too large to attach.")
                });
            }
            if !links.is_empty() {
                errors.push(tr(
                    "Links can't be attached; drop local files instead.",
                    "无法附加链接，请改为拖入本地文件。",
                ));
            }
        });
        if !errors.is_empty() {
            signals.notice.set(Some(errors.join(" ")));
        }
    }

    /// Adds pasted files and paths to the draft.
    pub fn paste_files(
        uris: Vec<String>,
        too_large: Vec<String>,
        files: Vec<DroppedFile>,
        _cx: &mut ModuleCx,
    ) {
        let store = store();
        let signals = signals();
        let Some(session) = store.active_session() else {
            return;
        };
        let workspace = store
            .active_workspace()
            .map(|workspace| PathBuf::from(workspace.path.get_untracked().as_ref()))
            .unwrap_or_default();
        let mut errors = Vec::new();
        session.draft.update(|draft| {
            for uri in &uris {
                if let Err(error) = draft_model::add_uri(draft, &workspace, uri) {
                    errors.push(error);
                }
            }
            for file in &files {
                if let Err(error) =
                    draft_model::add_bytes(draft, &file.name, &file.mime, file.data.clone())
                {
                    errors.push(error);
                }
            }
            for name in &too_large {
                errors.push(if chinese() {
                    format!("{name} 过大，无法附加。")
                } else {
                    format!("{name} is too large to attach.")
                });
            }
        });
        if !errors.is_empty() {
            signals.notice.set(Some(errors.join(" ")));
        }
    }

    /// Opens Settings on the Agents tab from the read-only card.
    pub fn open_agents(_cx: &mut ModuleCx) {
        store().open_settings_at(SettingsTab::Agents);
    }

    /// Resumes a queue paused after stopping.
    pub fn resume_queue(_cx: &mut ModuleCx) {
        with_session(|store, session| store.resume_queue(session.id));
    }

    /// Removes one queued entry.
    pub fn remove_queued(id: u64, _cx: &mut ModuleCx) {
        signals().notice.set(None);
        with_session(|store, session| store.remove_queued(session.id, id));
    }

    /// Promotes one queued entry to send immediately or steer the turn.
    pub fn promote_queued(id: u64, _cx: &mut ModuleCx) {
        let store = store();
        let Some(session) = store.active_session() else {
            return;
        };
        let notice = signals().notice;
        store.owner_handle().run(|| {
            spawn(async move {
                let outcome = store.promote_queued(session.id, id).await;
                notice.try_set(outcome_notice(&outcome));
            });
        });
    }

    /// Starts or finishes desktop voice input.
    pub fn toggle_voice(_cx: &mut ModuleCx) {
        with_session(|store, session| store.voice_control().toggle(store, session));
    }

    /// Cancels active voice input and restores the pre-recording draft.
    pub fn cancel_voice(_cx: &mut ModuleCx) {
        with_session(|store, session| store.voice_control().cancel(store, session));
    }

    /// Dismisses the voice notice banner.
    pub fn dismiss_voice_notice(_cx: &mut ModuleCx) {
        store().voice_control().notice.set(None);
    }

    /// Opens the OS microphone privacy settings.
    pub fn open_voice_settings(_cx: &mut ModuleCx) {
        let store = store();
        store.voice_control().open_system_settings(store);
    }

    /// Withdraws one queued entry back into the composer draft.
    pub fn withdraw_queued(id: u64, _cx: &mut ModuleCx) {
        let store = store();
        let Some(session) = store.active_session() else {
            return;
        };
        let notice = signals().notice;
        store.owner_handle().run(|| {
            spawn(async move {
                let Some(queued) = store.withdraw_queued(session.id, id).await else {
                    return;
                };
                let draft_sig = session.draft;
                let mut caret = 0u32;
                draft_sig.update(|draft| {
                    if draft.is_empty() {
                        *draft = queued;
                    } else {
                        if !queued.text.trim().is_empty() {
                            if !draft.text.is_empty() && !draft.text.ends_with('\n') {
                                draft.text.push_str("\n\n");
                            } else if !draft.text.is_empty() {
                                draft.text.push('\n');
                            }
                            draft.text.push_str(&queued.text);
                        }
                        let room =
                            draft_model::MAX_ATTACHMENTS.saturating_sub(draft.attachments.len());
                        draft
                            .attachments
                            .extend(queued.attachments.into_iter().take(room));
                    }
                    caret = draft.text.encode_utf16().count() as u32;
                    draft.caret = caret;
                });
                store.request_composer_focus(caret);
                notice.set(None);
            });
        });
    }

    /// Opens the agent/model picker (slash `/model`).
    pub fn open_picker(_cx: &mut ModuleCx) {
        signals().picker_open.set(true);
        Self::focus_input(_cx);
    }

    /// Closes the agent/model picker.
    pub fn close_picker(_cx: &mut ModuleCx) {
        signals().picker_open.set(false);
    }
}
