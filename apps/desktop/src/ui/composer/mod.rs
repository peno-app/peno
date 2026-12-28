//! Bottom composer: permission approval bar, input card, agent/model
//! selectors, send/stop controls and the workspace status strip (workspace
//! name and Git branch on the left, context usage on the right).

mod add_menu;
mod attachments;
mod queue;
mod selectors;
mod status;
pub(crate) mod voice;

use add_menu::add_menu;
use attachments::{attachment_strip, trigger_menu};
use queue::{outcome_notice, queue_panel};
use selectors::{permission_select, session_config_picker};
use status::status_strip;

use super::labels::effort_label;

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use nsh_base::theme;
use nsh_base::tooltip;
use nsh_base::{PopoverEvent, SelectEntry, SelectItem, button, popover};
use nsh_core::AccessibilityValue;
use nsh_core::Checked;
use nsh_core::LiveRegion;
use nsh_core::element::{ImageSrc, input, svg};
use nsh_core::picker::PickedStatus;
use nsh_core::prelude::*;

use crate::agent::events::{AttachmentKind, EffortState, ModelInfo, PermissionOption};
use crate::agent::provider::ProviderKind;
use crate::i18n::{chinese, tr};
use crate::state::composer::{
    self as draft_model, Attachment, ComposerDraft, LOCAL_COMMANDS, Trigger, TriggerKind,
};
use crate::state::skills;
use crate::state::workspace_drop::{
    FolderDropKind, FolderDropPreviewStyle, classify_folder_drop, folder_drop_preview_for,
    handle_message_box_drop, message_box_drop_label,
};
use crate::state::{
    BranchBlocker, BranchChoices, BranchRow, BranchSwitchError, BranchTarget, FollowUpBehavior,
    GitCheckout, GitOperation, PendingPermission, PermissionDecision, PermissionKind, SessionMeta,
    SessionModel, SessionStats, SessionStatus, Store, WorkspaceModel, WorktreeStatus,
    branch_choices,
};
use crate::ui::controls::{
    Button, ButtonTone, ControlSize, IconButton, IconButtonTone, QUEUE_ICON, RowButton, STEER_ICON,
    control_icon,
};
use crate::ui::format::{format_speed, format_tokens};
use crate::ui::sidebar::workspace_display_name;

// Inline 14px stroke icons (lucide-style, `currentColor` follows the theme).
const FOLDER_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>"#;
const GIT_BRANCH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="6" y1="3" x2="6" y2="15"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M18 9a9 9 0 0 1-9 9"/></svg>"#;
const COMMIT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><line x1="3" y1="12" x2="9" y2="12"/><line x1="15" y1="12" x2="21" y2="12"/></svg>"#;
pub(super) const CHECK_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"/></svg>"#;
pub(super) const COPY_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/></svg>"#;
const CHEVRON_DOWN_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#;
const SHIELD_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/><path d="M12 8v4"/><circle cx="12" cy="16" r="0.5" fill="currentColor"/></svg>"#;
const PAPERCLIP_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48"/></svg>"#;
const SKILL_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11 21.73a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73z"/><path d="M12 22V12"/><path d="m3.3 7 8.7 5 8.7-5"/><path d="m7.5 4.27 9 5.15"/></svg>"#;
const TERMINAL_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="4 17 10 11 4 5"/><line x1="12" x2="20" y1="19" y2="19"/></svg>"#;
pub(super) const PLUS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/><path d="M12 5v14"/></svg>"#;
const ARROW_LEFT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12 19-7-7 7-7"/><path d="M19 12H5"/></svg>"#;
const CHEVRON_RIGHT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"#;
pub(super) const FILE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/></svg>"#;
const SEND_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 19V5"/><path d="m5 12 7-7 7 7"/></svg>"#;

const BOLT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><path d="M14 2 4 14h7l-1 8 10-12h-7Z"/></svg>"#;
const CLOCK_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/></svg>"#;
const STOP_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><rect x="5" y="5" width="14" height="14" rx="2"/></svg>"#;
const SEARCH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="10.5" cy="10.5" r="7.5"/><path d="m16 16 5 5"/></svg>"#;
const INPUT_PAD_X: f32 = 21.0;
const INPUT_PAD_TOP: f32 = 18.0;
const INPUT_PAD_BOTTOM: f32 = 20.0;

fn icon(markup: &str) -> impl IntoElement {
    svg(ImageSrc::svg_markup(markup))
        .flex_none()
        .w(px(14.0))
        .h(px(14.0))
}

fn tooltip_bubble(label: impl Fn() -> String + 'static) -> impl IntoElement {
    view()
        .px(px(9.0))
        .py(px(6.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || theme().foreground),
        )
}

pub fn composer(store: Store, session: SessionModel, read_only: Memo<bool>) -> impl IntoElement {
    effect(move || {
        let _ = session.draft.get();
        store.sync_draft_title(session.id);
    });
    let permission = session.permission;
    let workspace = store.active_workspace();
    let git = workspace.map(|workspace| workspace.git);
    let notice = signal(Option::<String>::None);
    view()
        .flex_none()
        .w_full()
        .test_id("conversation-composer")
        .pb_4()
        .pt_2()
        .gap_3()
        .child(when(
            move || permission.with(Option::is_some),
            move || permission_bar(store, session),
        ))
        .child(when(
            move || !session.queue.with(Vec::is_empty) || session.queue_paused.get(),
            move || queue_panel(store, session, notice, read_only),
        ))
        .child(when(
            move || store.voice_control().notice.with(Option::is_some),
            move || voice::voice_notice_banner(store.voice_control(), store),
        ))
        .child(
            when(read_only, move || read_only_card(store, session)).otherwise(move || {
                view()
                    .w_full()
                    .gap_2()
                    .child(input_card(store, session, notice))
                    .child(status_strip(store, session, workspace, git))
            }),
        )
}

fn read_only_card(store: Store, session: SessionModel) -> impl IntoElement {
    view()
        .test_id("composer-read-only")
        .w_full()
        .min_h(px(88.0))
        .mb_10()
        .px_5()
        .py_4()
        .rounded_2xl()
        .bg(crate::ui::theme::surface_subtle)
        .flex_row()
        .items_center()
        .gap_4()
        .child(control_icon(super::EYE_ICON, 22.0))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap_1()
                .child(
                    text(move || {
                        let name = session.meta.with(|m| m.provider.display_name());
                        if chinese() {
                            format!("{name} 不可用")
                        } else {
                            format!("{name} is unavailable")
                        }
                    })
                    .text_size(px(15.0))
                    .font_weight(FontWeight::MEDIUM),
                )
                .child(
                    text(move || {
                        tr(
                            "You can still read this session. Enable the agent to send a message.",
                            "你仍可阅读此会话。启用智能体后即可发送消息。",
                        )
                    })
                    .text_sm()
                    .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            Button::tr("Open agents…", "打开智能体设置…")
                .test_id("composer-open-agents")
                .size(ControlSize::Lg)
                .tone(ButtonTone::Outline)
                .on_press(move || store.open_settings_at(crate::state::SettingsTab::Agents))
                .into_element(),
        )
}

fn permission_bar(store: Store, session: SessionModel) -> impl IntoElement {
    let permission = session.permission;
    let session_id = session.id;
    let selection = signal((String::new(), Vec::new()));
    let workspace = store.active_workspace();
    let is_question = computed(move || {
        permission.with(|pending| {
            pending
                .as_ref()
                .is_some_and(|p| p.kind == PermissionKind::Question)
        })
    });
    view()
        .test_id("permission-bar")
        .role(AccessibilityRole::Alert)
        .label(move || {
            if is_question.get() {
                tr("Agent question", "智能体提问")
            } else {
                tr("Approval required", "需要审批")
            }
        })
        .accessibility_live_region(|| LiveRegion::Assertive)
        .w_full()
        .rounded(px(18.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(crate::ui::theme::accent_line)
        .bg(move || theme().card)
        .p_5()
        .gap_5()
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(
                    view()
                        .flex_none()
                        .size(px(36.0))
                        .rounded_lg()
                        .bg(move || theme().secondary)
                        .text_color(crate::ui::theme::accent_ink)
                        .items_center()
                        .justify_center()
                        .child(control_icon(SHIELD_ICON, 20.0)),
                )
                .child(
                    text(move || {
                        if is_question.get() {
                            return tr("Agent question", "智能体提问");
                        }
                        let agent = session.meta.with(|meta| meta.provider.display_name());
                        let tool = pending_tool(&permission);
                        if peno_chat_presentation::tool_action(&tool)
                            == peno_chat_presentation::ToolAction::Run
                        {
                            if chinese() {
                                format!("允许 {agent} 运行此命令吗？")
                            } else {
                                format!("Allow {agent} to run this command?")
                            }
                        } else if chinese() {
                            format!("允许 {agent} 使用 {tool} 吗？")
                        } else {
                            format!("Allow {agent} to use {tool}?")
                        }
                    })
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(17.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().foreground),
                )
                .child(
                    text(move || {
                        let name = workspace
                            .as_ref()
                            .map(workspace_display_name)
                            .unwrap_or_default();
                        if is_question.get() {
                            let agent = session.meta.with(|meta| meta.provider.display_name());
                            format!("{agent} · {name}")
                        } else {
                            name
                        }
                    })
                    .max_w(relative(0.28))
                    .truncate()
                    .text_size(px(13.0))
                    .text_color(move || theme().muted_foreground),
                ),
        )
        .child(dynamic(move || {
            let Some(pending) = permission.get() else {
                return view().into_element();
            };
            let content = if pending.kind == PermissionKind::Question {
                question_prompt(store, session_id, pending, selection)
            } else {
                approval_prompt(store, session_id, pending)
            };
            view().w_full().child(content).into_element()
        }))
}

fn approval_prompt(store: Store, session_id: u64, pending: PendingPermission) -> AnyElement {
    let action = crate::state::tool_action_text(&pending.tool_name, &pending.input);
    let summary = if action.is_empty() {
        pending.summary
    } else {
        action.into_owned()
    };
    let tool_name = pending.tool_name;
    view()
        .w_full()
        .flex_col()
        .gap(px(12.0))
        .child(
            view()
                .w_full()
                .min_h(px(46.0))
                .px_4()
                .py_3()
                .rounded(move || theme().radius)
                .bg(crate::ui::theme::surface_subtle)
                .flex_row()
                .items_center()
                .gap_3()
                .child(control_icon(TERMINAL_ICON, 17.0))
                .child(
                    text(tool_name)
                        .font_family("monospace")
                        .text_size(px(13.0))
                        .max_w(relative(0.25))
                        .truncate()
                        .text_color(move || theme().muted_foreground),
                )
                .child(
                    scroll().flex_1().max_h(px(100.0)).child(
                        text(summary)
                            .test_id("permission-request-details")
                            .w_full()
                            .font_family("monospace")
                            .text_sm()
                            .line_height(px(21.0))
                            .text_color(move || theme().foreground)
                            .select_text(),
                    ),
                ),
        )
        .child(approval_actions(store, session_id))
        .into_element()
}

fn approval_actions(store: Store, session_id: u64) -> AnyElement {
    view()
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(
            Button::tr("Deny", "拒绝")
                .test_id("permission-deny")
                .size(ControlSize::Lg)
                .tone(ButtonTone::Danger)
                .on_press(move || store.respond_permission(session_id, PermissionDecision::Deny))
                .into_element(),
        )
        .child(view().flex_1())
        .child(
            Button::tr("Allow for session", "本次会话始终允许")
                .test_id("permission-allow-session")
                .accessibility_label(move || tr("Always Allow for Session", "本次会话始终允许"))
                .size(ControlSize::Lg)
                .tone(ButtonTone::Outline)
                .on_press(move || {
                    store.respond_permission(session_id, PermissionDecision::AllowAlways)
                })
                .into_element(),
        )
        .child(
            Button::tr("Allow once", "允许一次")
                .test_id("permission-allow-once")
                .accessibility_label(move || tr("Allow Once", "允许一次"))
                .size(ControlSize::Lg)
                .tone(ButtonTone::Primary)
                .on_press(move || {
                    store.respond_permission(session_id, PermissionDecision::AllowOnce)
                })
                .into_element(),
        )
        .into_element()
}

fn is_reject_choice(option: &PermissionOption) -> bool {
    option.kind.starts_with("reject") || option.kind == "deny"
}

fn question_prompt(
    store: Store,
    session_id: u64,
    pending: PendingPermission,
    selection: Signal<(String, Vec<String>)>,
) -> AnyElement {
    let current_key = format!(
        "{}:{}:{}",
        pending.request_id, pending.question_index, pending.summary
    );
    let has_reject = pending.options.iter().any(is_reject_choice);
    let multi_select = pending.multi_select;

    let mut body = view().w_full().flex_col().gap(px(10.0));
    let header = pending
        .header
        .clone()
        .filter(|header| !header.trim().is_empty());
    let show_progress = pending.question_total > 1;
    if header.is_some() || show_progress {
        let mut meta = view().w_full().flex_row().items_center().gap(px(8.0));
        match header {
            Some(header) => {
                meta = meta.child(
                    text(header)
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().muted_foreground)
                        .truncate(),
                );
            }
            None => {
                meta = meta.child(view().flex_1());
            }
        }
        if show_progress {
            meta = meta.child(
                text(format!(
                    "{} / {}",
                    pending.question_index + 1,
                    pending.question_total
                ))
                .flex_none()
                .px(px(6.0))
                .py(px(1.0))
                .rounded(px(999.0))
                .bg(move || theme().muted)
                .text_size(px(11.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().muted_foreground),
            );
        }
        body = body.child(meta);
    }
    body = body.child(
        text(pending.summary.clone())
            .w_full()
            .text_size(px(14.5))
            .font_weight(FontWeight::SEMIBOLD)
            .line_height(px(21.0))
            .text_color(move || theme().foreground),
    );

    let mut rows: Vec<AnyElement> = Vec::new();
    for (index, option) in pending.options.iter().enumerate() {
        let option_id = option.option_id.clone();
        let row = if multi_select {
            let selected_signal = selection;
            let selected_key = current_key.clone();
            let selected_option = option.option_id.clone();
            let is_selected: Rc<dyn Fn() -> bool> = Rc::new(move || {
                selected_signal
                    .with(|(key, values)| key == &selected_key && values.contains(&selected_option))
            });
            let key = current_key.clone();
            question_option_row(index, option, true, is_selected, move || {
                let option_id = option_id.clone();
                let key = key.clone();
                selection.update(|(selected_key, values)| {
                    if selected_key != &key {
                        *selected_key = key.clone();
                        values.clear();
                    }
                    if let Some(position) = values.iter().position(|value| value == &option_id) {
                        values.remove(position);
                    } else {
                        values.push(option_id.clone());
                    }
                });
            })
        } else {
            question_option_row(index, option, false, Rc::new(|| false), move || {
                store.respond_permission(
                    session_id,
                    PermissionDecision::Select(vec![option_id.clone()]),
                );
            })
        };
        rows.push(row);
    }
    body = body.child(
        scroll()
            .w_full()
            .max_h(px(360.0))
            .child(view().w_full().flex_col().gap(px(6.0)).children(rows)),
    );

    if multi_select {
        let key = current_key.clone();
        let disabled_key = key.clone();
        let label_key = key.clone();
        let mut footer = view().w_full().flex_row().items_center().gap(px(8.0));
        if !has_reject {
            footer = footer.child(question_deny_button(store, session_id));
        }
        footer = footer.child(view().flex_1()).child(
            Button::new(move || {
                let count = selection.with(|(selected_key, values)| {
                    if selected_key == &label_key {
                        values.len()
                    } else {
                        0
                    }
                });
                if count > 0 {
                    format!("{} ({count})", tr("Submit", "提交"))
                } else {
                    tr("Submit", "提交").to_owned()
                }
            })
            .size(ControlSize::Lg)
            .tone(ButtonTone::Primary)
            .test_id("permission-choice-submit")
            .disabled(move || {
                selection.with(|(selected_key, values)| {
                    selected_key != &disabled_key || values.is_empty()
                })
            })
            .on_press(move || {
                let values = selection.with(|(selected_key, values)| {
                    if selected_key == &key {
                        values.clone()
                    } else {
                        Vec::new()
                    }
                });
                if !values.is_empty() {
                    store.respond_permission(session_id, PermissionDecision::Select(values));
                    selection.set((String::new(), Vec::new()));
                }
            })
            .into_element()
            .into_element(),
        );
        body = body.child(footer);
    } else if !has_reject {
        body = body.child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(view().flex_1())
                .child(question_deny_button(store, session_id)),
        );
    }
    body.into_element()
}

fn question_deny_button(store: Store, session_id: u64) -> AnyElement {
    Button::tr("Deny", "拒绝")
        .size(ControlSize::Lg)
        .tone(ButtonTone::Danger)
        .test_id("permission-choice-deny")
        .on_press(move || store.respond_permission(session_id, PermissionDecision::Deny))
        .into_element()
        .into_element()
}

fn question_option_row(
    index: usize,
    option: &PermissionOption,
    multi_select: bool,
    selected: Rc<dyn Fn() -> bool>,
    on_press: impl Fn() + 'static,
) -> AnyElement {
    let test_id = format!("permission-choice-{index}");
    let title = option.name.clone();
    let description = option.description.clone();
    let accessibility_label = option.name.clone();

    let selected_bg = selected.clone();
    let selected_border = selected.clone();
    let hovered_selected = selected.clone();
    let hovered_selected_border = selected.clone();
    let indicator_border = selected.clone();
    let indicator_bg = selected.clone();
    let indicator_mark = selected.clone();
    let selected_state = selected;

    let mut indicator = view()
        .flex_none()
        .w(px(18.0))
        .h(px(18.0))
        .rounded(if multi_select { px(5.0) } else { px(9.0) })
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || {
            if indicator_border() {
                theme().primary
            } else {
                theme().input
            }
        })
        .bg(move || {
            if indicator_bg() {
                theme().primary
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .items_center()
        .justify_center();
    if multi_select {
        indicator = indicator.child(
            svg(ImageSrc::svg_markup(CHECK_ICON))
                .flex_none()
                .w(px(12.0))
                .h(px(12.0))
                .text_color(move || theme().primary_foreground)
                .opacity(move || if indicator_mark() { 1.0_f32 } else { 0.0_f32 }),
        );
    } else {
        indicator = indicator.child(
            view()
                .w(px(6.0))
                .h(px(6.0))
                .rounded_full()
                .bg(move || theme().primary_foreground)
                .opacity(move || if indicator_mark() { 1.0_f32 } else { 0.0_f32 }),
        );
    }

    let mut content = view()
        .flex_1()
        .min_w(px(0.0))
        .flex_col()
        .gap(px(2.0))
        .child(
            text(move || title.clone())
                .w_full()
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .line_height(px(18.0))
                .text_color(move || theme().foreground),
        );
    if let Some(description) = description {
        content = content.child(
            text(move || description.clone())
                .w_full()
                .text_size(px(12.0))
                .line_height(px(17.0))
                .text_color(move || theme().muted_foreground),
        );
    }

    button()
        .test_id(&test_id)
        .accessibility_label(move || Some(SharedString::from(accessibility_label.clone())))
        .role(move || {
            if multi_select {
                AccessibilityRole::Checkbox
            } else {
                AccessibilityRole::Radio
            }
        })
        .accessibility_state(move || AccessibilityState {
            checked: Some(if selected_state() {
                Checked::True
            } else {
                Checked::False
            }),
            ..Default::default()
        })
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .px(px(12.0))
        .py(px(10.0))
        .rounded(px(10.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || {
            if selected_border() {
                crate::ui::theme::accent_line()
            } else {
                theme().border
            }
        })
        .bg(move || {
            if selected_bg() {
                theme().secondary
            } else {
                theme().card
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if hovered_selected() {
                    theme().secondary
                } else {
                    theme().muted
                }
            })
            .border_color(move || {
                if hovered_selected_border() {
                    crate::ui::theme::accent_line()
                } else {
                    theme().input
                }
            })
        })
        .transition_colors()
        .duration(move || if reduce_motion() { 0.0_f32 } else { 120.0_f32 })
        .active(|s| s.opacity(0.9))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .on_press(on_press)
        .child(indicator)
        .child(content)
        .into_element()
}

fn pending_tool(permission: &Signal<Option<PendingPermission>>) -> String {
    permission.with(|pending| {
        pending
            .as_ref()
            .map(|pending| pending.tool_name.clone())
            .unwrap_or_default()
    })
}

fn active_workspace_path(store: Store) -> PathBuf {
    store
        .active_workspace()
        .map(|workspace| PathBuf::from(workspace.path.get_untracked().as_ref()))
        .unwrap_or_default()
}

#[derive(Clone)]
enum Suggestion {
    Mention(String),
    Command {
        name: String,
        description: String,
        local: bool,
    },
    Skill {
        name: String,
        description: String,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SuggestionGroup {
    Local,
    Agent,
    Skill,
}

impl SuggestionGroup {
    fn key(self) -> &'static str {
        match self {
            SuggestionGroup::Local => "local",
            SuggestionGroup::Agent => "agent",
            SuggestionGroup::Skill => "skill",
        }
    }

    fn label(self) -> (&'static str, &'static str) {
        match self {
            SuggestionGroup::Local => ("Local", "本地"),
            SuggestionGroup::Agent => ("Agent", "智能体"),
            SuggestionGroup::Skill => ("Skills", "技能"),
        }
    }
}

pub(super) const SUGGESTION_GROUP_HEIGHT: f32 = 20.0;

pub(super) fn suggestion_group_heading(
    group: SuggestionGroup,
    prefix: &'static str,
) -> impl IntoElement {
    let (label_en, label_zh) = group.label();
    let label = tr(label_en, label_zh);
    view()
        .test_id(&format!("{prefix}-group-{}", group.key()))
        .h(px(SUGGESTION_GROUP_HEIGHT))
        .items_center()
        .px(px(8.0))
        .child(
            text(label)
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().muted_foreground),
        )
}

impl Suggestion {
    fn group(&self) -> Option<SuggestionGroup> {
        match self {
            Suggestion::Mention(_) => None,
            Suggestion::Command { local: true, .. } => Some(SuggestionGroup::Local),
            Suggestion::Command { local: false, .. } => Some(SuggestionGroup::Agent),
            Suggestion::Skill { .. } => Some(SuggestionGroup::Skill),
        }
    }

    fn name(&self) -> Option<&str> {
        match self {
            Suggestion::Mention(_) => None,
            Suggestion::Command { name, .. } | Suggestion::Skill { name, .. } => Some(name),
        }
    }

    fn replacement(&self, provider: ProviderKind) -> String {
        match self {
            Suggestion::Mention(path) => format!("{} ", draft_model::format_mention(path)),
            Suggestion::Command { name, .. } => format!("/{name} "),
            Suggestion::Skill { name, .. } => {
                format!("{} ", skills::skill_token(provider, name))
            }
        }
    }
}

const COMMAND_RESULT_LIMIT: usize = 12;
const SKILL_RESULT_LIMIT: usize = 30;

fn composer_catalog(store: Store, session: SessionModel) -> skills::Catalog {
    composer_catalog_impl(store, session, true)
}

fn composer_catalog_snapshot(store: Store, session: SessionModel) -> skills::Catalog {
    composer_catalog_impl(store, session, false)
}

fn composer_catalog_impl(
    store: Store,
    session: SessionModel,
    subscribe_skills: bool,
) -> skills::Catalog {
    let provider = session.meta.with_untracked(|meta| meta.provider);
    let reported = session
        .slash_commands
        .with_untracked(|commands| commands.clone());
    let scanned = store
        .active_workspace()
        .map(|workspace| {
            if subscribe_skills {
                store.agent_skills(workspace, provider)
            } else {
                store.agent_skills_snapshot(workspace, provider)
            }
        })
        .unwrap_or_default();
    skills::build_catalog(provider, &reported, &scanned)
}

fn command_suggestions(
    store: Store,
    session: SessionModel,
    query: &str,
    limit: usize,
) -> Vec<Suggestion> {
    let query = query.to_ascii_lowercase();
    let catalog = composer_catalog(store, session);
    let mut items = Vec::new();
    let mut names = Vec::new();
    for command in LOCAL_COMMANDS {
        if query.is_empty() || command.name.contains(&query) {
            names.push(command.name.to_owned());
            items.push(Suggestion::Command {
                name: command.name.to_owned(),
                description: command.description(),
                local: true,
            });
        }
    }
    for command in catalog.commands {
        if query.is_empty() || command.name.to_ascii_lowercase().contains(&query) {
            if names
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&command.name))
            {
                continue;
            }
            let description = if command.description.is_empty() {
                tr("Agent command", "智能体命令")
            } else {
                command.description
            };
            items.push(Suggestion::Command {
                name: command.name,
                description,
                local: false,
            });
        }
    }
    items.truncate(limit);
    items
}

fn skill_suggestions(
    store: Store,
    session: SessionModel,
    query: &str,
    search_description: bool,
    limit: usize,
) -> Vec<Suggestion> {
    let query = query.to_ascii_lowercase();
    let catalog = composer_catalog(store, session);
    let mut ranked: Vec<(u8, String, Suggestion)> = catalog
        .skills
        .into_iter()
        .filter_map(|skill| {
            let lower_name = skill.name.to_ascii_lowercase();
            let rank = if query.is_empty() {
                0
            } else if lower_name == query {
                1
            } else if lower_name.starts_with(&query) {
                2
            } else if lower_name.contains(&query) {
                3
            } else if search_description && skill.description.to_ascii_lowercase().contains(&query)
            {
                4
            } else {
                return None;
            };
            let description = if skill.description.is_empty() {
                tr("Skill", "技能")
            } else {
                skill.description
            };
            Some((
                rank,
                lower_name,
                Suggestion::Skill {
                    name: skill.name,
                    description,
                },
            ))
        })
        .collect();
    ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    ranked
        .into_iter()
        .take(limit)
        .map(|(_, _, item)| item)
        .collect()
}

fn suggestion_items(store: Store, session: SessionModel, trigger: &Trigger) -> Vec<Suggestion> {
    match trigger.kind {
        TriggerKind::Mention => {
            let Some(workspace) = store.active_workspace() else {
                return Vec::new();
            };
            store
                .search_workspace_files(workspace, &trigger.query)
                .into_iter()
                .map(Suggestion::Mention)
                .collect()
        }
        TriggerKind::Slash => {
            let mut items =
                command_suggestions(store, session, &trigger.query, COMMAND_RESULT_LIMIT);
            items.extend(skill_suggestions(
                store,
                session,
                &trigger.query,
                true,
                SKILL_RESULT_LIMIT,
            ));
            items
        }
        TriggerKind::Skill => {
            let provider = session.meta.with(|meta| meta.provider);
            if provider != ProviderKind::Codex {
                return Vec::new();
            }
            skill_suggestions(store, session, &trigger.query, false, SKILL_RESULT_LIMIT)
        }
    }
}

fn picked_skill_token(
    item: &Suggestion,
    provider: ProviderKind,
    text: &str,
    trigger: &Trigger,
) -> Option<String> {
    match item {
        Suggestion::Skill { name, .. }
            if text[..trigger.start_byte.min(text.len())].trim().is_empty() =>
        {
            Some(skills::skill_token(provider, name))
        }
        _ => None,
    }
}

fn apply_suggestion(
    draft_sig: Signal<ComposerDraft>,
    trigger: &Trigger,
    replacement: &str,
    picked_skill: Option<&str>,
    input_ref: ElementRef,
) {
    let draft = draft_sig.get();
    let (text, caret) = draft_model::apply_trigger(&draft.text, trigger, replacement);
    draft_sig.update(|draft| {
        let previous = draft.picked_skill.clone();
        draft.text = text;
        draft.caret = caret;
        let leading = draft_model::leading_token(&draft.text).to_owned();
        draft.picked_skill = match picked_skill {
            Some(token) => Some(token.to_owned()),
            None => previous.filter(|token| token == &leading),
        };
    });
    input_ref.set_selection(caret, caret);
    input_ref.focus();
}

fn apply_selected_suggestion(
    draft_sig: Signal<ComposerDraft>,
    provider: ProviderKind,
    selected: &Suggestion,
    trigger: &Trigger,
    input_ref: ElementRef,
) {
    let draft = draft_sig.get();
    let replacement = selected.replacement(provider);
    let picked = picked_skill_token(selected, provider, &draft.text, trigger);
    apply_suggestion(
        draft_sig,
        trigger,
        &replacement,
        picked.as_deref(),
        input_ref,
    );
}

fn apply_add_suggestion(
    draft_sig: Signal<ComposerDraft>,
    provider: ProviderKind,
    selected: &Suggestion,
    input_ref: ElementRef,
) {
    if matches!(selected, Suggestion::Mention(_)) {
        return;
    }
    let draft = draft_sig.get();
    let replacement = selected.replacement(provider);
    let (text, caret) = draft_model::apply_leading_command(&draft.text, &replacement);
    let picked = match selected {
        Suggestion::Skill { name, .. } => Some(skills::skill_token(provider, name)),
        _ => None,
    };
    draft_sig.update(|draft| {
        draft.text = text;
        draft.caret = caret;
        draft.picked_skill = picked;
    });
    input_ref.set_selection(caret, caret);
    input_ref.focus();
}

#[allow(clippy::too_many_arguments)]
fn handle_submit(
    store: Store,
    session: SessionModel,
    draft_sig: Signal<ComposerDraft>,
    config_open: Signal<bool>,
    highlight: Signal<usize>,
    dismissed: Signal<bool>,
    input_ref: ElementRef,
    notice: Signal<Option<String>>,
) {
    let draft = draft_sig.get();
    if draft.is_empty() {
        return;
    }
    let provider = session.meta.with(|meta| meta.provider);
    if let Some(trigger) = draft_model::detect_trigger(&draft.text, draft.caret)
        && !dismissed.get()
    {
        let items = suggestion_items(store, session, &trigger);
        if !items.is_empty() {
            let index = highlight.get().min(items.len() - 1);
            let selected = &items[index];
            let leading_position = draft.text[..trigger.start_byte.min(draft.text.len())]
                .trim()
                .is_empty();
            let exact = trigger.kind != TriggerKind::Mention
                && leading_position
                && matches!(selected, Suggestion::Command { .. })
                && selected
                    .name()
                    .is_some_and(|name| name.eq_ignore_ascii_case(&trigger.query));
            if exact {
                if let Suggestion::Command {
                    name, local: true, ..
                } = selected
                    && name.eq_ignore_ascii_case("model")
                    && draft.attachments.is_empty()
                {
                    draft_sig.update(|draft| {
                        draft.text.clear();
                        draft.caret = 0;
                        draft.picked_skill = None;
                    });
                    store.ensure_models_loaded(session.id);
                    config_open.set(true);
                    input_ref.focus();
                    return;
                }
                submit_draft(store, session, notice);
                return;
            }
            apply_selected_suggestion(draft_sig, provider, selected, &trigger, input_ref);
            return;
        }
    }
    let picked_leading = draft
        .picked_skill
        .as_deref()
        .is_some_and(|token| token == draft_model::leading_token(&draft.text));
    if !picked_leading
        && draft.attachments.is_empty()
        && let Some((name, _args)) = draft_model::parse_leading_slash(&draft.text)
        && name.eq_ignore_ascii_case("model")
    {
        draft_sig.update(|draft| {
            draft.text.clear();
            draft.caret = 0;
            draft.picked_skill = None;
        });
        store.ensure_models_loaded(session.id);
        config_open.set(true);
        input_ref.focus();
        return;
    }
    submit_draft(store, session, notice);
}

fn submit_draft(store: Store, session: SessionModel, notice: Signal<Option<String>>) {
    store.voice_control().stop_internal();
    // Optimistic clearing swaps Send for Stop. The RPC must outlive that button,
    // but a session switch before the first poll must not send someone else's draft.
    store.owner_handle().run(|| {
        spawn(async move {
            if store.active_session() != Some(session) {
                return;
            }
            let outcome = store.send_composer_with(None).await;
            notice.try_set(outcome_notice(&outcome));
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

fn input_card(
    store: Store,
    session: SessionModel,
    notice: Signal<Option<String>>,
) -> impl IntoElement {
    let draft_sig = session.draft;
    let height = signal(px(0.0));
    let config_open = signal(false);
    let permission_open = signal(false);
    // Opening the standalone Settings window closes any composer menu left open
    // in the main window.
    effect(move || {
        if store.settings_open_signal().get() {
            config_open.set(false);
            permission_open.set(false);
        }
    });
    let highlight = signal(0usize);
    let dismissed = signal(false);
    let drag_active = signal(false);
    let input_ref = element_ref();
    let last_focus_request = std::rc::Rc::new(std::cell::Cell::new(0_u64));
    effect(move || {
        if let Some((generation, caret)) = store.composer_focus_request_signal().get()
            && last_focus_request.get() != generation
        {
            last_focus_request.set(generation);
            input_ref.set_selection(caret, caret);
            input_ref.focus();
        }
    });
    let card_ref = element_ref();
    let voice = store.voice_control();
    cleanup(move || voice.stop_internal());
    let status = computed(move || session.meta.with(|meta| meta.status));
    view()
        .test_id("composer-card")
        .element_ref(&card_ref)
        .w_full()
        .rounded(px(20.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .transition_colors()
        .duration(move || if reduce_motion() { 0.0_f32 } else { 180.0_f32 })
        .ease_out()
        .border_color(move || {
            if drag_active.get() || message_box_folder_kind(store).is_some() {
                crate::ui::theme::brand_accent()
            } else if voice.active.get() {
                crate::ui::theme::brand_accent().opacity(0.55)
            } else {
                theme().input.opacity(0.85)
            }
        })
        .focus_within(|s| {
            s.outline(px(1.5))
                .outline_offset(px(2.0))
                .outline_color(move || theme().ring)
        })
        .bg(move || theme().card)
        .flex_col()
        .on_file_drag_enter(move |event: &FileDragEvent| {
            let kind = classify_folder_drop(&event.uris, &event.links, false);
            if store.folder_drop_blocked() {
                drag_active.set(false);
                store.clear_folder_drop_preview();
            } else if matches!(
                kind,
                FolderDropKind::Workspace(_) | FolderDropKind::MultipleDirs | FolderDropKind::Mixed
            ) {
                drag_active.set(false);
                store.set_folder_drop_preview(folder_drop_preview_for(
                    kind,
                    FolderDropPreviewStyle::MessageBox,
                ));
            } else {
                store.set_folder_drop_preview(None);
                drag_active.set(true);
            }
        })
        .on_file_drag_leave(move || {
            drag_active.set(false);
            store.schedule_folder_drop_leave();
        })
        .on_file_drop(move |event: &FileDropEvent| {
            drag_active.set(false);
            store.clear_folder_drop_preview();
            if store.folder_drop_blocked() {
                return;
            }
            let kind = classify_folder_drop(&event.uris, &event.links, !event.files.is_empty());
            if matches!(
                kind,
                FolderDropKind::Workspace(_) | FolderDropKind::MultipleDirs | FolderDropKind::Mixed
            ) {
                handle_message_box_drop(store, kind);
                return;
            }
            let workspace = active_workspace_path(store);
            let mut errors = Vec::new();
            draft_sig.update(|draft| {
                for uri in &event.uris {
                    if let Err(error) = draft_model::add_uri(draft, &workspace, uri) {
                        errors.push(error);
                    }
                }
                for file in &event.files {
                    if file.status == PickedStatus::TooLarge
                        || (file.data.bytes().is_empty() && file.len > 0)
                    {
                        errors.push(format!("{} is too large to attach.", file.name));
                        continue;
                    }
                    if let Err(error) = draft_model::add_bytes(
                        draft,
                        &file.name,
                        &file.mime,
                        file.data.bytes().to_vec(),
                    ) {
                        errors.push(error);
                    }
                }
                if !event.links.is_empty() {
                    errors.push(tr(
                        "Links can't be attached; drop local files instead.",
                        "无法附加链接，请改为拖入本地文件。",
                    ));
                }
            });
            if !errors.is_empty() {
                notice.set(Some(errors.join(" ")));
            }
        })
        // Input area + menus + attachments. The card's horizontal and top
        // padding belongs to the input itself so clicks there enter editing.
        .child(
            view()
                .w_full()
                .flex_col()
                .child(when(
                    move || drag_active.get() || message_box_folder_kind(store).is_some(),
                    move || {
                        view().w_full().px(px(16.0)).pt(px(8.0)).child(
                            view()
                                .w_full()
                                .px(px(10.0))
                                .py(px(8.0))
                                .rounded(px(8.0))
                                .border_1()
                                .border_color(move || crate::ui::theme::brand_accent().opacity(0.6))
                                .bg(move || theme().accent)
                                .child(
                                    text(move || match message_box_folder_kind(store) {
                                        Some(kind) => message_box_drop_label(&kind),
                                        None => tr(
                                            "Drop files here to attach them",
                                            "将文件拖到此处以添加附件",
                                        ),
                                    })
                                    .text_size(px(12.0))
                                    .text_color(move || theme().foreground),
                                ),
                        )
                    },
                ))
                .child(attachment_strip(store, draft_sig))
                .child(when(
                    move || notice.get().is_some(),
                    move || {
                        view().w_full().px(px(16.0)).pt(px(8.0)).child(
                            text(move || notice.get().unwrap_or_default())
                                .w_full()
                                .role(AccessibilityRole::Alert)
                                .accessibility_live_region(|| LiveRegion::Assertive)
                                .text_size(px(11.0))
                                .text_color(move || theme().destructive),
                        )
                    },
                ))
                .child(
                    view()
                        .test_id("composer-input-area")
                        .accessible(false)
                        .w_full()
                        .px(px(INPUT_PAD_X))
                        .pt(px(INPUT_PAD_TOP))
                        .pb(px(INPUT_PAD_BOTTOM))
                        .cursor(Cursor::Text)
                        .on_press(move || input_ref.focus())
                        .child(
                            input()
                                .test_id("composer-input")
                                .value(move || draft_sig.with(|draft| draft.text.clone()))
                                .accessibility_value(move || {
                                    Some(AccessibilityValue {
                                        text: Some(
                                            draft_sig.with(|draft| draft.text.clone()).into(),
                                        ),
                                        ..Default::default()
                                    })
                                })
                                .on_change(move |text: &str| {
                                    let next = text.to_owned();
                                    if voice.active.get_untracked()
                                        && next != draft_sig.get_untracked().text
                                    {
                                        let new_caret = next.encode_utf16().count() as u32;
                                        voice.on_manual_edit(&next, new_caret);
                                    }
                                    draft_sig.update(|draft| {
                                        let old_len = draft.text.encode_utf16().count() as u32;
                                        let new_len = next.encode_utf16().count() as u32;
                                        let was_at_end = draft.caret >= old_len;
                                        draft.text = next;
                                        if was_at_end && new_len >= old_len {
                                            draft.caret = new_len;
                                        } else {
                                            draft.caret = draft.caret.min(new_len);
                                        }
                                        let leading =
                                            draft_model::leading_token(&draft.text).to_owned();
                                        if draft
                                            .picked_skill
                                            .as_deref()
                                            .is_some_and(|token| token != leading)
                                        {
                                            draft.picked_skill = None;
                                        }
                                    });
                                    dismissed.set(false);
                                    highlight.set(0);
                                    notice.set(None);
                                })
                                .on_selection_change(move |selection: &Selection| {
                                    let end = selection.end;
                                    draft_sig.update(|draft| {
                                        let len = draft.text.encode_utf16().count() as u32;
                                        draft.caret = end.min(len);
                                    });
                                    highlight.set(0);
                                })
                                .on_key_press(move |key: &str| {
                                    if key == "Escape" && voice.active.get_untracked() {
                                        voice.cancel(session, input_ref);
                                        return;
                                    }
                                    if key == "Escape"
                                        && !dismissed.get()
                                        && draft_sig.with(|draft| {
                                            draft_model::detect_trigger(&draft.text, draft.caret)
                                                .is_some()
                                        })
                                    {
                                        dismissed.set(true);
                                    }
                                })
                                .on_paste(move |paste: &PasteEvent| {
                                    let mut errors = Vec::new();
                                    draft_sig.update(|draft| {
                                        let workspace = active_workspace_path(store);
                                        for uri in &paste.uris {
                                            if let Err(error) =
                                                draft_model::add_uri(draft, &workspace, uri)
                                            {
                                                errors.push(error);
                                            }
                                        }
                                        for file in &paste.files {
                                            if let Err(error) = draft_model::add_bytes(
                                                draft,
                                                &file.name,
                                                &file.mime,
                                                file.data.clone(),
                                            ) {
                                                errors.push(error);
                                            }
                                        }
                                        for file in &paste.too_large {
                                            errors.push(if chinese() {
                                                format!("{} 过大，无法附加。", file.name)
                                            } else {
                                                format!("{} is too large to attach.", file.name)
                                            });
                                        }
                                    });
                                    if !errors.is_empty() {
                                        notice.set(Some(errors.join(" ")));
                                    }
                                })
                                .placeholder(move || composer_placeholder(store, session))
                                .hint(move || {
                                    tr(
                                        "Enter to send, Shift+Enter for a new line",
                                        "Enter 发送，Shift+Enter 换行",
                                    )
                                })
                                .label(move || {
                                    let name =
                                        session.meta.with(|meta| meta.provider.display_name());
                                    SharedString::from(if chinese() {
                                        format!("向 {name} 发送消息")
                                    } else {
                                        format!("Message {name}")
                                    })
                                })
                                .role(AccessibilityRole::Textbox)
                                .multiline(true)
                                .submit_behavior(SubmitBehavior::Submit)
                                .auto_capitalize(AutoCapitalize::None)
                                .auto_correct(false)
                                .text_base()
                                .caret_color(move || nsh_core::element::color(theme().ring))
                                .text_color(move || theme().foreground)
                                .placeholder_color(move || {
                                    nsh_core::element::color(theme().muted_foreground)
                                })
                                .bg(AdaptiveColor::TRANSPARENT)
                                .w_full()
                                .h(move || height.get().min(px(180.0)).max(px(22.0)))
                                .element_ref(&input_ref)
                                .on_content_size_change(move |size: &Size<Points>| {
                                    height.set(size.height);
                                })
                                .on_submit(move |_: &str| {
                                    handle_submit(
                                        store,
                                        session,
                                        draft_sig,
                                        config_open,
                                        highlight,
                                        dismissed,
                                        input_ref,
                                        notice,
                                    );
                                }),
                        ),
                ),
        )
        // Controls row: attach and permissions on the left; the combined
        // agent/model/thinking picker and send/stop right-aligned together.
        .child(
            view()
                .w_full()
                .px(px(15.0))
                .pt(px(11.0))
                .pb(px(11.0))
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(add_menu(store, session, notice, input_ref))
                .child(when(
                    move || session.permission_modes.with(|modes| modes.len() > 1),
                    move || permission_select(store, session, permission_open),
                ))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_row()
                        .items_center()
                        .justify_end()
                        .gap(px(6.0))
                        .child(session_config_picker(store, session, config_open))
                        .child(voice::voice_controls(store, session, voice, input_ref))
                        // One trailing slot: typing a follow-up replaces Stop with Queue or Steer.
                        .child(
                            when(
                                move || {
                                    status.get() != SessionStatus::Idle
                                        && draft_sig.with(ComposerDraft::is_empty)
                                },
                                move || transport_button(store, session, notice, true),
                            )
                            .otherwise(move || transport_button(store, session, notice, false)),
                        ),
                ),
        )
        .child(trigger_menu(
            store, session, draft_sig, highlight, dismissed, input_ref, card_ref,
        ))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SendAction {
    Send,
    Queue,
    Steer,
}

fn send_action(store: Store, session: SessionModel) -> SendAction {
    if session.meta.with(|meta| meta.status) == SessionStatus::Idle {
        return SendAction::Send;
    }
    let behavior = store.follow_up_behavior_signal().get();
    if behavior == FollowUpBehavior::Steer && session.can_steer.get() {
        SendAction::Steer
    } else {
        SendAction::Queue
    }
}

fn send_button_label(store: Store, session: SessionModel) -> String {
    match send_action(store, session) {
        SendAction::Send => tr("Send", "发送").to_owned(),
        SendAction::Queue => tr("Queue", "排队").to_owned(),
        SendAction::Steer => tr("Steer", "插入").to_owned(),
    }
}

fn send_button_tooltip(store: Store, session: SessionModel) -> String {
    match send_action(store, session) {
        SendAction::Send => tr("Send message", "发送消息").to_owned(),
        SendAction::Queue => tr(
            "Queue for after the current turn",
            "排队，当前回合结束后发送",
        )
        .to_owned(),
        SendAction::Steer => {
            if session.meta.with(|meta| meta.provider) == ProviderKind::Claude {
                tr(
                    "Interrupt the current reply and steer",
                    "中断当前回复并插入这条消息",
                )
                .to_owned()
            } else {
                tr("Steer the running turn", "插入当前回合").to_owned()
            }
        }
    }
}

fn composer_placeholder(store: Store, session: SessionModel) -> String {
    let meta = session.meta.get();
    let name = meta.provider.display_name();
    match meta.status {
        SessionStatus::WaitingPermission => {
            tr("Reply after reviewing this request…", "审核请求后再回复…")
        }
        SessionStatus::Running if !session.queue.with(Vec::is_empty) => {
            tr("Add another follow-up…", "继续添加后续消息…")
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

fn transport_button(
    store: Store,
    session: SessionModel,
    notice: Signal<Option<String>>,
    stop: bool,
) -> impl IntoElement {
    let disabled = computed(move || !stop && session.draft.with(ComposerDraft::is_empty));
    let tooltip_id = if stop {
        "composer-stop-tooltip"
    } else {
        "composer-send-tooltip"
    };
    view()
        .flex_none()
        .tooltip(
            tooltip()
                .placement(Placement::Top)
                .offset(Points(6.0))
                .child(view().test_id(tooltip_id).child(tooltip_bubble(move || {
                    if stop {
                        tr("Stop the current turn", "停止当前回合")
                    } else {
                        send_button_tooltip(store, session)
                    }
                }))),
        )
        .child(
            button()
                .test_id(if stop {
                    "composer-stop"
                } else {
                    "composer-send"
                })
                .accessibility_label(move || {
                    let label = if stop {
                        tr("Stop", "停止")
                    } else {
                        send_button_label(store, session)
                    };
                    Some(SharedString::from(label))
                })
                .disabled(disabled)
                .flex_none()
                .size(px(40.0))
                .rounded_full()
                .items_center()
                .justify_center()
                .bg(move || {
                    if disabled.get() {
                        theme().muted
                    } else {
                        theme().primary
                    }
                })
                .text_color(move || {
                    if disabled.get() {
                        theme().muted_foreground
                    } else {
                        theme().primary_foreground
                    }
                })
                .transition_colors()
                .transition_transform()
                .duration(move || if reduce_motion() { 0.0_f32 } else { 150.0_f32 })
                .hover(|s| s.opacity(0.9))
                .active(|s| {
                    s.opacity(0.8)
                        .scale(if reduce_motion() { 1.0 } else { 0.95 })
                })
                .disabled_style(|s| s.opacity(1.0).scale(1.0))
                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
                .on_press(move || {
                    if stop {
                        store.voice_control().stop_internal();
                        store.stop_active();
                    } else {
                        submit_draft(store, session, notice);
                    }
                })
                .child(dynamic(move || {
                    let icon = if stop {
                        STOP_ICON
                    } else {
                        match send_action(store, session) {
                            SendAction::Send => SEND_ICON,
                            SendAction::Queue => QUEUE_ICON,
                            SendAction::Steer => STEER_ICON,
                        }
                    };
                    control_icon(icon, 21.0).into_element()
                })),
        )
}
