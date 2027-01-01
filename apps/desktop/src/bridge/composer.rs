//! Composer state and commands for the TSX composer shell. Rust still owns the
//! authoritative draft, suggestion menu, voice session and status strip.

use nsh_core::element::{computed, create_root, global};
use nsh_core::prelude::*;

use super::store;
use crate::i18n::{chinese, tr};
use crate::state::{FollowUpBehavior, SendMode, SessionStatus, Store};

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
        }
    }
}

#[derive(Clone, Copy)]
struct ComposerSignals {
    notice: Signal<Option<String>>,
    picker_open: Signal<bool>,
    highlight: Signal<usize>,
    dismissed: Signal<bool>,
    input_ref: ElementRef,
}

fn signals() -> ComposerSignals {
    let slot = global::<Option<ComposerSignals>>();
    if let Some(existing) = slot.get_untracked() {
        return existing;
    }
    let (_, created) = create_root(|| ComposerSignals {
        notice: signal(None),
        picker_open: signal(false),
        highlight: signal(0),
        dismissed: signal(false),
        input_ref: element_ref(),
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

pub fn input_ref() -> ElementRef {
    signals().input_ref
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
            }
        })
    }

    /// Replaces the draft text and caret, preserving suggestion state.
    pub fn set_draft(text: String, _cx: &mut ModuleCx) {
        with_session(|store, session| {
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
            signals().notice.set(None);
        });
    }

    /// Updates the caret position after a selection change.
    pub fn set_caret(caret: u32, _cx: &mut ModuleCx) {
        with_session(|_store, session| {
            session.draft.update(|draft| {
                let len = draft.text.encode_utf16().count() as u32;
                draft.caret = caret.min(len);
            });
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
