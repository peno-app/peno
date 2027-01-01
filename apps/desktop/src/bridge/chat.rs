//! Chat timeline state and commands, exposed per row so a streamed delta
//! invalidates only the row whose item changed.

use std::cell::RefCell;
use std::path::Path;
use std::time::Instant;

use nsh_core::element::{computed, create_root};
use nsh_core::prelude::*;

use super::store;
use crate::agent::events::AttachmentKind;
use crate::agent::reducer::{NoticeTone, ToolStatus, TurnSummary};
use crate::i18n::{chinese, tr};
use crate::state::{ItemData, ItemSlot, SessionModel, SessionStatus, Store};
use crate::ui::chat::process::{TimelineRow, project_rows, slot_process_step};
use crate::ui::chat::time::{
    format_absolute_message_time, format_clock_time, format_relative_message_time, now_unix_millis,
};
use crate::ui::chat::tools::{tool_input_detail, tool_kind_icon, tool_row_label};
use crate::ui::chat::{markdown_resolve_image_src, turn_stats_exact_line, turn_stats_line};
use peno_chat_presentation::{PREVIEW_STEPS, ProcessStats, effective_open, message_preview};

/// The conversation header and the session's transient states.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ChatHeader {
    /// Whether a session is open (false shows the workspace welcome).
    pub active: bool,
    /// Workspace or bot name shown before the title.
    pub workspace: String,
    /// Header icon as SVG.
    pub workspace_icon: String,
    /// Session title.
    pub title: String,
    /// `idle`, `working` or `waiting`; empty when no session is open.
    pub status: String,
    /// Status label in the interface language.
    pub status_label: String,
    /// Status icon as SVG.
    pub status_icon: String,
    /// `muted`, `accent` or `destructive`.
    pub status_tone: String,
    /// The last turn ended with an error.
    pub interrupted: bool,
    /// The started session's provider is disabled.
    pub read_only: bool,
    /// The provider session id can be copied.
    pub copy_id_enabled: bool,
    /// Restoring a saved transcript.
    pub restoring: bool,
    /// Empty draft session before the first message.
    pub empty_draft: bool,
    /// Subtitle shown under the draft intro.
    pub draft_subtitle: String,
    /// Waiting for the first streamed output of a turn.
    pub pending: bool,
    /// Waiting indicator label.
    pub pending_label: String,
    /// Show the `/` and `@` hint under the composer.
    pub hint: bool,
    /// Has at least one non-bot workspace.
    pub has_workspace: bool,
    /// Workspace welcome illustration as SVG.
    pub folder_artwork: String,
    /// Empty timeline heading.
    pub empty_heading: String,
    /// Empty timeline body.
    pub empty_body: String,
}

/// One lightweight timeline row descriptor. Streaming text never changes it.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct RowMeta {
    /// Stable key across the session's lifetime.
    pub key: String,
    /// Row kind: `user`, `assistant`, `notice`, `turnResult`,
    /// `modelSwitch` or `process`.
    pub kind: String,
    /// Top padding in points.
    pub top: f32,
    /// This response row starts a new byline group.
    pub starts: bool,
    /// This response row continues a byline group.
    pub continues: bool,
    /// First row in the timeline.
    pub first: bool,
    /// Whether to draw the vertical trace line.
    pub trace: bool,
    /// Top inset of the trace line.
    pub trace_top: f32,
    /// Bottom inset of the trace line.
    pub trace_bottom: f32,
    /// Author byline of the first response row.
    pub byline: Option<BylineView>,
    /// Completion check mark beside the final answer.
    pub check: bool,
}

/// The byline above a response group.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct BylineView {
    /// Test id suffix.
    pub key: String,
    /// Provider or bot name.
    pub name: String,
    /// Clock time (HH:MM), when known.
    pub clock: String,
    /// Provider icon as SVG, or empty for a bot avatar.
    pub icon: String,
    /// Custom bot avatar id, when set.
    pub avatar: String,
    /// Icon size in points.
    pub size: f32,
}

/// The full timeline index: keys and layout flags only.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct TimelineIndex {
    /// Rows in reading order.
    pub rows: Vec<RowMeta>,
    /// A waiting bubble belongs at the end of the list.
    pub pending: bool,
    /// Label of the waiting bubble.
    pub pending_label: String,
    /// Version of the session's item list, for list resets.
    pub version: u32,
}

/// A message attachment.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct AttachmentView {
    /// File name.
    pub name: String,
    /// Formatted size with the file name.
    pub label: String,
    /// Thumbnail source, when the attachment is an image.
    pub src: Option<String>,
    /// Alt text.
    pub alt: String,
}

/// User message body.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct UserView {
    /// Plain text.
    pub text: String,
    /// Attachments in order.
    pub attachments: Vec<AttachmentView>,
}

/// Assistant message body.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct AssistantView {
    /// Markdown source.
    pub markdown: String,
    /// The reply is still streaming.
    pub streaming: bool,
    /// Show the copy action on this final answer.
    pub copy: bool,
    /// Compact completion stats, when a turn result was absorbed.
    pub stats: String,
    /// Exact completion stats for the tooltip.
    pub stats_exact: String,
}

/// A notice line.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct NoticeView {
    /// Notice text.
    pub text: String,
    /// `info`, `warning` or `error`.
    pub tone: String,
}

/// Expanded body of one thinking or tool step.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct StepBody {
    /// Thinking text, when this is a thinking step.
    pub thinking: String,
    /// Tool result output.
    pub result: Option<String>,
    /// Pretty-printed tool input.
    pub input: String,
    /// Images returned with a tool result.
    pub images: Vec<ToolImageView>,
}

/// An image returned with a tool result.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ToolImageView {
    /// Data URI.
    pub src: String,
    /// Accessibility label.
    pub alt: String,
}

/// One step inside a process group.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct StepView {
    /// Stable key.
    pub key: String,
    /// `thinking` or `tool`.
    pub kind: String,
    /// Step header label.
    pub label: String,
    /// Accessibility label.
    pub accessible: String,
    /// Step icon as SVG.
    pub icon: String,
    /// Elapsed seconds.
    pub duration: String,
    /// `running`, `awaiting`, `failed`, `done` or `muted`.
    pub status: String,
    /// Whether the detail disclosure is open.
    pub open: bool,
    /// Expanded detail, when open.
    pub body: Option<StepBody>,
}

/// A one-line live preview of a step.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PreviewRow {
    /// Stable key.
    pub key: String,
    /// `tool` or `thinking`.
    pub kind: String,
    /// Step icon as SVG, empty for thinking.
    pub icon: String,
    /// One-line summary.
    pub summary: String,
}

/// A grouped run of thinking and tool steps.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ProcessView {
    /// Header title.
    pub title: String,
    /// Header detail.
    pub detail: String,
    /// Accessibility label.
    pub accessible: String,
    /// Elapsed seconds.
    pub elapsed: String,
    /// Whether the disclosure is open.
    pub open: bool,
    /// Whether the group belongs to a live turn.
    pub live: bool,
    /// A step awaits approval.
    pub awaiting: bool,
    /// A step failed.
    pub failed: bool,
    /// A step was interrupted or denied.
    pub interrupted: bool,
    /// Exactly one step; its header is the step's own disclosure.
    pub single: bool,
    /// Live preview lines below a folded header.
    pub preview: Vec<PreviewRow>,
    /// Steps shown inside the expanded body.
    pub steps: Vec<StepView>,
}

/// All data for one timeline row, recomputed only when that row changes.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct RowView {
    /// Stable key.
    pub key: String,
    /// Relative time label for the hover footer.
    pub time_relative: String,
    /// Absolute time label for the tooltip.
    pub time_absolute: String,
    /// User body.
    pub user: Option<UserView>,
    /// Assistant body.
    pub assistant: Option<AssistantView>,
    /// Notice body.
    pub notice: Option<NoticeView>,
    /// Standalone turn result line.
    pub turn_result: Option<String>,
    /// Error tone for a standalone turn result.
    pub turn_error: bool,
    /// Model switch divider label.
    pub model_switch: Option<String>,
    /// Process group.
    pub process: Option<ProcessView>,
}

fn status_label(meta: &crate::state::SessionMeta) -> String {
    let cost = meta
        .cost_usd
        .map(|cost| format!(" · ${cost:.3}"))
        .unwrap_or_default();
    match meta.status {
        SessionStatus::Idle => format!("{}{cost}", tr("Idle", "空闲")),
        SessionStatus::Running => tr("Working…", "运行中…"),
        SessionStatus::WaitingPermission => tr("Waiting for approval", "等待审批"),
    }
}

fn pending_label(session: SessionModel) -> String {
    let after_output = session.items.with(|items| {
        items
            .iter()
            .rev()
            .find_map(|slot| {
                slot.data.with_untracked(|data| match data {
                    ItemData::User { .. } => Some(false),
                    ItemData::Assistant { .. } | ItemData::Thinking { .. } | ItemData::Tool(_) => {
                        Some(true)
                    }
                    _ => None,
                })
            })
            .unwrap_or(false)
    });
    if after_output {
        tr("Thinking…", "正在思考…")
    } else {
        let name = session.meta.with(|m| m.provider.display_name());
        if chinese() {
            format!("正在等待 {name}…")
        } else {
            format!("Waiting for {name}…")
        }
    }
}

fn header_state(store: Store) -> ChatHeader {
    let Some(session) = store.active_session() else {
        return ChatHeader {
            active: false,
            workspace: String::new(),
            workspace_icon: String::new(),
            title: String::new(),
            status: String::new(),
            status_label: String::new(),
            status_icon: String::new(),
            status_tone: "muted".to_owned(),
            interrupted: false,
            read_only: false,
            copy_id_enabled: false,
            restoring: false,
            empty_draft: false,
            draft_subtitle: String::new(),
            pending: false,
            pending_label: String::new(),
            hint: false,
            has_workspace: store
                .workspaces_signal()
                .with(|list| list.iter().any(|w| w.bot_owner.is_none())),
            folder_artwork: crate::ui::folder_artwork(),
            empty_heading: tr("Start a new conversation", "开始一段新对话"),
            empty_body: tr(
                "Send a message below to start the conversation.",
                "在下方输入消息，Agent 会在当前项目目录中开始工作。",
            ),
        };
    };
    let meta = session.meta.get();
    let bot_name = meta.bot_id.and_then(|id| {
        store.bots_signal().with(|bots| {
            bots.iter()
                .find(|b| b.id == id)
                .map(|b| (b.name.clone(), b.avatar_id().to_owned()))
        })
    });
    let workspace = if bot_name.is_some() {
        tr("Bots", "Bot")
    } else {
        store
            .active_workspace()
            .map(|ws| crate::ui::workspace_display_name(&ws))
            .unwrap_or_default()
    };
    let interrupted = session.items.with(|items| {
        items.last().is_some_and(|slot| {
            slot.data.with_untracked(|data| {
                matches!(data, ItemData::TurnResult(result) if result.is_error)
                    || matches!(
                        data,
                        ItemData::Notice {
                            tone: NoticeTone::Error,
                            ..
                        }
                    )
            })
        })
    });
    let read_only = meta.started
        && meta.status == SessionStatus::Idle
        && store.agents_signal().with(|agents| {
            agents
                .iter()
                .find(|agent| agent.kind == meta.provider)
                .is_some_and(|agent| !store.is_status_selectable(agent))
        });
    let restoring = session.history_loading.get()
        && session.items.with(Vec::is_empty)
        && meta.status == SessionStatus::Idle;
    let empty_draft = !restoring
        && !meta.started
        && meta.status == SessionStatus::Idle
        && meta.bot_id.is_none()
        && session.items.with(Vec::is_empty);
    let pending = meta.status == SessionStatus::Running && !session.active_output.get();
    let pending_label = pending_label(session);
    let status = match meta.status {
        SessionStatus::Running | SessionStatus::WaitingPermission => "working",
        SessionStatus::Idle => "idle",
    };
    let (status_label, status_icon, status_tone) = match meta.status {
        SessionStatus::Running | SessionStatus::WaitingPermission => (
            status_label(&meta),
            crate::ui::theme::signal_icon().to_owned(),
            "accent",
        ),
        SessionStatus::Idle if read_only => (tr("Read only", "只读"), EYE_ICON.to_owned(), "muted"),
        SessionStatus::Idle if interrupted => (
            tr("Interrupted", "已中断"),
            ALERT_ICON.to_owned(),
            "destructive",
        ),
        SessionStatus::Idle if meta.draft => (tr("Ready", "就绪"), CHECK_ICON.to_owned(), "muted"),
        SessionStatus::Idle => (status_label(&meta), CHECK_ICON.to_owned(), "muted"),
    };
    let draft_subtitle = store.active_workspace().map_or_else(String::new, |ws| {
        let name = crate::ui::workspace_display_name(&ws);
        match ws.git.get() {
            Some(checkout) => format!("{name}   /   {}", checkout.label()),
            None => name,
        }
    });
    let title = if meta.bot_home
        && let Some((name, _)) = &bot_name
    {
        name.clone()
    } else {
        meta.title.clone()
    };
    let workspace_icon = if bot_name.is_some() {
        BOT_ICON.to_owned()
    } else {
        FOLDER_HEADER_ICON.to_owned()
    };
    ChatHeader {
        active: true,
        workspace,
        workspace_icon,
        title,
        status: status.to_owned(),
        status_label,
        status_icon,
        status_tone: status_tone.to_owned(),
        interrupted,
        read_only,
        copy_id_enabled: meta.session_id.is_some(),
        restoring,
        empty_draft,
        draft_subtitle,
        pending,
        pending_label,
        hint: empty_draft,
        has_workspace: store
            .workspaces_signal()
            .with(|list| list.iter().any(|w| w.bot_owner.is_none())),
        folder_artwork: crate::ui::folder_artwork(),
        empty_heading: tr("Start a new conversation", "开始一段新对话"),
        empty_body: tr(
            "Send a message below to start the conversation.",
            "在下方输入消息，Agent 会在当前项目目录中开始工作。",
        ),
    }
}

fn row_metas(
    store: Store,
    session: SessionModel,
    rows: &[TimelineRow],
    _pending: bool,
) -> Vec<RowMeta> {
    let provider = session.meta.with(|m| m.provider);
    let bot = session.meta.with(|m| m.bot_id).and_then(|id| {
        store.bots_signal().with(|bots| {
            bots.iter()
                .find(|b| b.id == id)
                .map(|b| (b.name.clone(), b.avatar_id().to_owned()))
        })
    });
    let mut out = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let slot = row.first_slot();
        let is_response = row.is_response();
        let previous = index.checked_sub(1).and_then(|i| rows.get(i));
        let next = rows.get(index + 1);
        let starts = is_response && !previous.is_some_and(TimelineRow::is_response);
        let continues = is_response && next.is_some_and(TimelineRow::is_response);
        let first = index == 0;
        let top = if first {
            40.0
        } else if starts {
            12.0
        } else if row.is_user() {
            24.0
        } else {
            8.0
        };
        let trace = is_response && (continues || row.is_process());
        let check = matches!(
            row,
            TimelineRow::Item {
                final_answer: true,
                turn_result: Some(_),
                ..
            }
        );
        let byline = if starts {
            let (name, avatar) = match &bot {
                Some((name, avatar)) => (name.clone(), avatar.clone()),
                None => (provider.display_name().to_owned(), String::new()),
            };
            Some(BylineView {
                key: slot.key.to_string(),
                name,
                clock: slot
                    .created_at_ms
                    .filter(|&ms| ms > 0)
                    .map(format_clock_time)
                    .unwrap_or_default(),
                icon: if avatar.is_empty() {
                    peno_provider_icons::svg(provider.as_str())
                        .unwrap_or_default()
                        .to_owned()
                } else {
                    String::new()
                },
                avatar,
                size: 32.0,
            })
        } else {
            None
        };
        out.push(RowMeta {
            key: slot.key.to_string(),
            kind: row_kind(row).to_owned(),
            top,
            starts,
            continues,
            first,
            trace,
            trace_top: if starts { top + 36.0 } else { 0.0 },
            trace_bottom: if continues { 0.0 } else { 24.0 },
            byline,
            check,
        });
    }
    out
}

fn row_kind(row: &TimelineRow) -> &'static str {
    match row {
        TimelineRow::Process(_) => "process",
        TimelineRow::Item { slot, .. } => slot.data.with_untracked(|data| match data {
            ItemData::User { .. } => "user",
            ItemData::Assistant { .. } => "assistant",
            ItemData::Thinking { .. } | ItemData::Tool(_) => "process",
            ItemData::Notice { .. } => "notice",
            ItemData::TurnResult(_) => "turnResult",
            ItemData::ModelSwitch { .. } => "modelSwitch",
        }),
    }
}

fn status_of_tool(status: ToolStatus) -> &'static str {
    match status {
        ToolStatus::Running => "running",
        ToolStatus::AwaitingPermission => "awaiting",
        ToolStatus::Failed => "failed",
        ToolStatus::Done => "done",
        ToolStatus::Denied | ToolStatus::Interrupted => "muted",
    }
}

fn step_body(slot: ItemSlot) -> Option<StepBody> {
    let mut body = StepBody {
        thinking: String::new(),
        result: None,
        input: String::new(),
        images: Vec::new(),
    };
    let mut has = false;
    slot.data.with(|data| match data {
        ItemData::Thinking { text, .. } => {
            body.thinking = text.clone();
            has = true;
        }
        ItemData::Tool(tool) => {
            body.result = tool.result.clone();
            body.input = tool_input_detail(&tool.input);
            body.images = tool
                .images
                .iter()
                .map(|image| ToolImageView {
                    src: image.data_uri(),
                    alt: tr("View tool image", "查看工具图片"),
                })
                .collect();
            has = tool.result.is_some() || !body.input.is_empty() || !body.images.is_empty();
        }
        _ => {}
    });
    has.then_some(body)
}

fn step_view(slot: ItemSlot, expanded: bool) -> StepView {
    let kind = slot.data.with_untracked(|data| match data {
        ItemData::Thinking { .. } => "thinking",
        _ => "tool",
    });
    let (label, accessible, icon, status) = slot.data.with(|data| match data {
        ItemData::Thinking { streaming, .. } => {
            let labels = crate::i18n::process_labels();
            let label = if *streaming {
                labels.thinking_progress().to_owned()
            } else {
                labels.thinking(*streaming, duration_of(slot))
            };
            (
                label.clone(),
                label,
                String::new(),
                if *streaming { "running" } else { "done" },
            )
        }
        ItemData::Tool(tool) => {
            let row = tool_row_label(&tool.name, &tool.input, tool.status);
            let labels = crate::i18n::process_labels();
            let accessible = format!(
                "{} {} — {} ({})",
                tr("Tool", "工具"),
                tool.name,
                row,
                labels.tool_status(tool.status.into())
            );
            (
                row,
                accessible,
                tool_kind_icon(&tool.name).to_owned(),
                status_of_tool(tool.status),
            )
        }
        _ => (String::new(), String::new(), String::new(), "muted"),
    });
    let duration = slot
        .started_at
        .zip(slot.finished_at.get())
        .map(|(start, end)| {
            format!(
                "{:.1} s",
                end.saturating_duration_since(start).as_secs_f32()
            )
        })
        .unwrap_or_default();
    StepView {
        key: slot.key.to_string(),
        kind: kind.to_owned(),
        label,
        accessible,
        icon,
        duration,
        status: status.to_owned(),
        open: expanded && slot.open.get(),
        body: if expanded && slot.open.get() {
            step_body(slot)
        } else {
            None
        },
    }
}

fn duration_of(slot: ItemSlot) -> Option<u64> {
    slot.data.with(|data| match data {
        ItemData::Thinking { duration_ms, .. } => *duration_ms,
        _ => None,
    })
}

fn row_view(row: &TimelineRow, clock: Signal<Instant>, workspace: &Path) -> RowView {
    let created_at_ms = row.first_slot().created_at_ms;
    let time_relative = created_at_ms
        .filter(|&ms| ms > 0)
        .map(|ms| {
            clock.get();
            format_relative_message_time(ms, now_unix_millis())
        })
        .unwrap_or_default();
    let time_absolute = created_at_ms
        .filter(|&ms| ms > 0)
        .map(format_absolute_message_time)
        .unwrap_or_default();
    let mut view = RowView {
        key: String::new(),
        time_relative,
        time_absolute,
        user: None,
        assistant: None,
        notice: None,
        turn_result: None,
        turn_error: false,
        model_switch: None,
        process: None,
    };
    match row {
        TimelineRow::Item {
            slot,
            final_answer,
            turn_result,
        } => {
            view.key = slot.key.to_string();
            let data = slot.data.get();
            match data {
                ItemData::User { text, attachments } => {
                    view.user = Some(UserView {
                        text: text.clone(),
                        attachments: attachments
                            .iter()
                            .map(|a| AttachmentView {
                                name: a.name.clone(),
                                label: format!(
                                    "{} · {}",
                                    a.name,
                                    crate::state::composer::format_size(a.size)
                                ),
                                src: if a.kind == AttachmentKind::Image {
                                    a.preview.clone()
                                } else {
                                    None
                                },
                                alt: a.name.clone(),
                            })
                            .collect(),
                    });
                }
                ItemData::Assistant { text, streaming } => {
                    let has_text = !text.trim().is_empty();
                    let stats = turn_result.map_or_else(String::new, |slot| {
                        slot.data.with(|data| match data {
                            ItemData::TurnResult(summary) => turn_stats_line(summary),
                            _ => String::new(),
                        })
                    });
                    let stats_exact = turn_result.map_or_else(String::new, |slot| {
                        slot.data.with(|data| match data {
                            ItemData::TurnResult(summary) => turn_stats_exact_line(summary),
                            _ => String::new(),
                        })
                    });
                    view.assistant = Some(AssistantView {
                        markdown: text.clone(),
                        streaming,
                        copy: *final_answer && !streaming && has_text,
                        stats,
                        stats_exact,
                    });
                }
                ItemData::Notice { text, tone } => {
                    view.notice = Some(NoticeView {
                        text: text.clone(),
                        tone: match tone {
                            NoticeTone::Info => "info",
                            NoticeTone::Warning => "warning",
                            NoticeTone::Error => "error",
                        }
                        .to_owned(),
                    });
                }
                ItemData::TurnResult(summary) => {
                    view.turn_result = Some(turn_summary_line(&summary));
                    view.turn_error = summary.is_error;
                }
                ItemData::ModelSwitch { from, to } => {
                    view.model_switch =
                        Some(peno_chat_presentation::model_switch_label(&from, &to));
                }
                ItemData::Thinking { .. } | ItemData::Tool(_) => {}
            }
        }
        TimelineRow::Process(group) => {
            view.key = group.key.to_string();
            let members = &group.members;
            let single = members.len() == 1;
            let first = members[0];
            let steps: Vec<_> = members
                .iter()
                .map(|slot| slot_process_step(*slot))
                .collect();
            let mut stats = ProcessStats::default();
            let labels = crate::i18n::process_labels();
            for step in steps.iter().flatten() {
                stats.record(step.clone(), labels);
            }
            if group.live {
                stats.active = true;
            }
            let awaiting = stats.awaiting > 0;
            let start = members.iter().filter_map(|slot| slot.started_at).min();
            let elapsed = start
                .and_then(|start| {
                    let end = if stats.active {
                        clock.get();
                        Instant::now()
                    } else {
                        members
                            .iter()
                            .filter_map(|slot| slot.finished_at.get())
                            .max()?
                    };
                    Some(format!(
                        "{:.1} s",
                        end.saturating_duration_since(start).as_secs_f32()
                    ))
                })
                .unwrap_or_default();
            let open = if single {
                first.open.get()
            } else {
                effective_open(members[0].fold.get(), awaiting)
            };
            let (title, detail) = if single {
                let label = first.data.with(|data| match data {
                    ItemData::Thinking { .. } => {
                        crate::ui::chat::thinking::thinking_label_for(data)
                    }
                    ItemData::Tool(tool) => tool_row_label(&tool.name, &tool.input, tool.status),
                    _ => String::new(),
                });
                (label, String::new())
            } else {
                (
                    labels.group_title(&stats),
                    labels.group_detail(&stats, None),
                )
            };
            let accessible = if detail.is_empty() {
                title.clone()
            } else {
                format!("{title} — {detail}")
            };
            let preview = if !single && group.live && !open {
                members[members.len().saturating_sub(PREVIEW_STEPS)..]
                    .iter()
                    .map(|slot| {
                        let (kind, icon, summary) = slot.data.with(|data| match data {
                            ItemData::Thinking {
                                text,
                                streaming,
                                duration_ms,
                                ..
                            } => (
                                "thinking",
                                String::new(),
                                message_preview(text)
                                    .unwrap_or_else(|| labels.thinking(*streaming, *duration_ms)),
                            ),
                            ItemData::Tool(tool) => (
                                "tool",
                                tool_kind_icon(&tool.name).to_owned(),
                                tool_row_label(&tool.name, &tool.input, tool.status),
                            ),
                            _ => ("thinking", String::new(), String::new()),
                        });
                        PreviewRow {
                            key: slot.key.to_string(),
                            kind: kind.to_owned(),
                            icon,
                            summary,
                        }
                    })
                    .collect()
            } else {
                Vec::new()
            };
            view.process = Some(ProcessView {
                title,
                detail,
                accessible,
                elapsed,
                open,
                live: group.live,
                awaiting,
                failed: stats.failed > 0,
                interrupted: stats.interrupted > 0,
                single,
                preview,
                steps: members.iter().map(|slot| step_view(*slot, true)).collect(),
            });
        }
    }
    let _ = workspace;
    view
}

fn turn_summary_line(summary: &TurnSummary) -> String {
    summary
        .note
        .clone()
        .unwrap_or_else(|| turn_stats_line(summary))
}

fn find_slot(store: Store, key: u64) -> Option<ItemSlot> {
    store
        .active_session()?
        .items
        .with(|items| items.iter().copied().find(|slot| slot.key == key))
}

fn find_row(store: Store, key: u64) -> Option<TimelineRow> {
    let session = store.active_session()?;
    let status = session.meta.with(|m| m.status);
    let items = session.items.get();
    let rows = project_rows(&items, status == SessionStatus::Idle);
    rows.into_iter().find(|row| row.first_slot().key == key)
}

fn row_memo(key: u64) -> Memo<RowView> {
    let slot = global::<RefCell<std::collections::HashMap<u64, Memo<RowView>>>>();
    if let Some(memo) = slot.with(|map| map.borrow().get(&key).copied()) {
        return memo;
    }
    let store = store();
    let (_, memo) = create_root(move || {
        let clock = store.clock_signal();
        let session = store.active_session();
        let workspace = store
            .session_cwd(session.map(|s| s.id).unwrap_or(0))
            .unwrap_or_default();
        computed(move || {
            let Some(row) = find_row(store, key) else {
                return RowView {
                    key: key.to_string(),
                    time_relative: String::new(),
                    time_absolute: String::new(),
                    user: None,
                    assistant: None,
                    notice: None,
                    turn_result: None,
                    turn_error: false,
                    model_switch: None,
                    process: None,
                };
            };
            let mut view = row_view(&row, clock, &workspace);
            view.key = key.to_string();
            view
        })
    });
    slot.with(|map| {
        map.borrow_mut().insert(key, memo);
    });
    memo
}

const FOLDER_HEADER_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>"#;
const BOT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M5 7h14q2 0 2 2v9q0 2-2 2H5q-2 0-2-2V9q0-2 2-2ZM12 7V3H9M8 12v3m8-3v3M1 12v4m22-4v4"/></svg>"#;
const EYE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><path d="M2 12Q12-4 22 12 12 28 2 12ZM15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0"/></svg>"#;
const ALERT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M10.4 4a1.8 1.8 0 0 1 3.2 0l8 14a2 2 0 0 1-1.6 3H4a2 2 0 0 1-1.6-3ZM12 9v5m0 3v.2"/></svg>"#;
const CHECK_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="m9 12 2 2 4-4"/></svg>"#;

/// Chat header, timeline and commands.
#[module]
pub struct Chat;

#[module]
impl Chat {
    /// The header and transient page states.
    pub fn state(_cx: &mut ModuleCx) -> Memo<ChatHeader> {
        let store = store();
        computed(move || header_state(store))
    }

    /// The timeline's lightweight row index. Streaming text never changes it.
    pub fn rows(_cx: &mut ModuleCx) -> Memo<TimelineIndex> {
        let store = store();
        computed(move || {
            let Some(session) = store.active_session() else {
                return TimelineIndex {
                    rows: Vec::new(),
                    pending: false,
                    pending_label: String::new(),
                    version: 0,
                };
            };
            let status = session.meta.with(|m| m.status);
            let pending = status == SessionStatus::Running && !session.active_output.get();
            let items = session.items.get();
            let rows = project_rows(&items, status == SessionStatus::Idle);
            TimelineIndex {
                rows: row_metas(store, session, &rows, pending),
                pending,
                pending_label: pending_label(session),
                version: session.id as u32,
            }
        })
    }

    /// One row's live data. Cached per stable key so only the affected row
    /// recomputes when a streamed delta arrives.
    pub fn row(key: String, _cx: &mut ModuleCx) -> Memo<RowView> {
        row_memo(key.parse::<u64>().unwrap_or(u64::MAX))
    }

    /// Toggles one step's detail disclosure.
    pub fn toggle_open(key: String, _cx: &mut ModuleCx) {
        let Some(slot) = find_slot(store(), key.parse::<u64>().unwrap_or(u64::MAX)) else {
            return;
        };
        slot.open.update(|v| *v = !*v);
    }

    /// Toggles a multi-step process group's disclosure.
    pub fn toggle_fold(key: String, _cx: &mut ModuleCx) {
        let Some(TimelineRow::Process(group)) =
            find_row(store(), key.parse::<u64>().unwrap_or(u64::MAX))
        else {
            return;
        };
        let awaiting = group.members.iter().any(|slot| {
            slot.data.with(|data| matches!(data, ItemData::Tool(tool) if tool.status == ToolStatus::AwaitingPermission))
        });
        if awaiting || group.members.len() == 1 {
            return;
        }
        let next = !effective_open(group.members[0].fold.get(), awaiting);
        group.members[0].fold.set(Some(next));
    }

    /// Shows an image in the full-window viewer.
    pub fn open_image(src: String, alt: String, _cx: &mut ModuleCx) {
        store().open_image_preview(src, alt);
    }

    /// Resolves a Markdown image against the active session's directory.
    pub fn resolve_image(src: String, _cx: &mut ModuleCx) -> String {
        let store = store();
        let workspace = store
            .active_session()
            .and_then(|session| store.session_cwd(session.id))
            .unwrap_or_default();
        markdown_resolve_image_src(&src, &workspace)
    }

    /// Resolves a Markdown image against the session's directory and opens it.
    pub fn open_markdown_image(src: String, alt: String, _cx: &mut ModuleCx) {
        let store = store();
        let workspace = store
            .active_session()
            .and_then(|session| store.session_cwd(session.id))
            .unwrap_or_default();
        store.open_image_preview(markdown_resolve_image_src(&src, &workspace), alt);
    }

    /// Opens the rename dialog for the active session.
    pub fn rename_session(_cx: &mut ModuleCx) {
        store().request_rename_active_session();
    }

    /// Copies the active session's provider id to the clipboard.
    pub fn copy_session_id(_cx: &mut ModuleCx) {
        let Some(session) = store().active_session() else {
            return;
        };
        if let Some(id) = session.meta.with_untracked(|m| m.session_id.clone()) {
            drop(nsh_core::element::set_clipboard_text(id));
        }
    }

    /// Opens the folder picker from the workspace welcome.
    pub fn open_folder(_cx: &mut ModuleCx) {
        store().open_folder_dialog();
    }

    /// Starts a new session from the workspace welcome.
    pub fn new_session(_cx: &mut ModuleCx) {
        store().new_session();
    }
}
