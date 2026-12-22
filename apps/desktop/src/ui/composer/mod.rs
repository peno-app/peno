//! Bottom composer: permission approval bar, input card, agent/model
//! selectors, send/stop controls and the workspace status strip (Git branch
//! on the left, context usage on the right).

mod attachments;
mod selectors;
mod status;

use attachments::{attach_button, attachment_strip, trigger_menu};
use selectors::{agent_select, effort_select, model_select, permission_select};
use status::status_strip;

use std::path::PathBuf;
use std::time::Duration;

use nsh_base::theme;
use nsh_base::tooltip;
use nsh_base::{SelectEntry, SelectEvent, SelectItem, button, select};
use nsh_core::element::{ImageSrc, input, svg};
use nsh_core::ClipInset;
use nsh_core::file_dialog::OpenDialog;
use nsh_core::picker::PickedStatus;
use nsh_core::prelude::*;
use nsh_core::LiveRegion;

use crate::agent::events::{AttachmentKind, EffortState, ModelInfo, PermissionMode};
use crate::agent::icons::provider_icon;
use crate::agent::provider::{self, ProviderKind};
use crate::i18n::{chinese, tr};
use crate::state::composer::{
    self as draft_model, Attachment, ComposerDraft, LOCAL_COMMANDS, Trigger, TriggerKind,
};
use crate::state::{
    GitCheckout, PermissionDecision, PendingPermission, SessionMeta, SessionModel, SessionStats,
    SessionStatus, Store,
};
use crate::ui::{format_speed, format_tokens, ghost_button, primary_button};

// Inline 14px stroke icons (lucide-style, `currentColor` follows the theme).
const GIT_BRANCH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="6" y1="3" x2="6" y2="15"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M18 9a9 9 0 0 1-9 9"/></svg>"#;
const COMMIT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><line x1="3" y1="12" x2="9" y2="12"/><line x1="15" y1="12" x2="21" y2="12"/></svg>"#;
const CHECK_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"/></svg>"#;
const SHIELD_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/><path d="M12 8v4"/><circle cx="12" cy="16" r="0.5" fill="currentColor"/></svg>"#;
const PAPERCLIP_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48"/></svg>"#;
const FILE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/></svg>"#;
const SEND_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m22 2-7 20-4-9-9-4Z"/><path d="M22 2 11 13"/></svg>"#;

const INPUT_PAD_X: f32 = 16.0;
const INPUT_PAD_TOP: f32 = 12.0;
const INPUT_PAD_BOTTOM: f32 = 32.0;

fn icon(markup: &str) -> impl IntoElement {
    svg(ImageSrc::svg_markup(markup))
        .flex_none()
        .w(px(14.0))
        .h(px(14.0))
}

pub fn composer(store: Store, session: SessionModel) -> impl IntoElement {
    let permission = session.permission;
    let git = store.active_workspace().map(|workspace| workspace.git);
    view()
        .flex_none()
        .w_full()
        .px(px(24.0))
        .pb(px(20.0))
        .pt(px(10.0))
        .flex_col()
        .gap(px(12.0))
        .child(when(
            move || permission.get().is_some(),
            move || permission_bar(store, session),
        ))
        .child(input_card(store, session, git))
}

fn permission_bar(store: Store, session: SessionModel) -> impl IntoElement {
    let permission = session.permission;
    let session_id = session.id;
    view()
        .test_id("permission-bar")
        .role(AccessibilityRole::Alert)
        .w_full()
        .rounded(px(18.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().destructive.opacity(0.35))
        .bg(move || theme().card.opacity(0.88))
        .shadow_sm()
        .px(px(14.0))
        .py(px(12.0))
        .flex_col()
        .gap(px(10.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    view()
                        .flex_none()
                        .text_color(move || theme().destructive)
                        .child(icon(SHIELD_ICON)),
                )
                .child(
                    text(move || tr("Approval required", "需要审批"))
                        .flex_none()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().destructive),
                )
                .child(
                    view()
                        .flex_none()
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(5.0))
                        .bg(move || theme().secondary)
                        .child(
                            text(move || pending_tool(&permission))
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || theme().foreground),
                        ),
                )
                .child(
                    text(move || pending_summary(&permission))
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(12.0))
                        .text_color(move || theme().muted_foreground)
                        .truncate(),
                ),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .child(ghost_button("Deny", "拒绝", move || {
                    store.respond_permission(session_id, PermissionDecision::Deny)
                }))
                .child(ghost_button(
                    "Always Allow for Session",
                    "本次会话始终允许",
                    move || {
                        store.respond_permission(session_id, PermissionDecision::AllowAlways)
                    },
                ))
                .child(primary_button("Allow Once", "允许一次", move || {
                    store.respond_permission(session_id, PermissionDecision::AllowOnce)
                })),
        )
}

fn pending_tool(permission: &Signal<Option<PendingPermission>>) -> String {
    permission.with(|pending| {
        pending
            .as_ref()
            .map(|pending| pending.tool_name.clone())
            .unwrap_or_default()
    })
}

fn pending_summary(permission: &Signal<Option<PendingPermission>>) -> String {
    permission.with(|pending| {
        pending
            .as_ref()
            .map(|pending| pending.summary.clone())
            .unwrap_or_default()
    })
}

fn active_workspace_path(store: Store) -> PathBuf {
    store
        .active_workspace()
        .map(|workspace| PathBuf::from(workspace.path.get_untracked().as_ref()))
        .unwrap_or_default()
}

enum Suggestion {
    Mention(String),
    Command {
        name: String,
        description: String,
        local: bool,
    },
}

impl Suggestion {
    fn replacement(&self) -> String {
        match self {
            Suggestion::Mention(path) => format!("{} ", draft_model::format_mention(path)),
            Suggestion::Command { name, .. } => format!("/{name} "),
        }
    }
}

fn suggestion_items(store: Store, session: SessionModel, trigger: &Trigger) -> Vec<Suggestion> {
    let query = trigger.query.to_ascii_lowercase();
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
            let provider_commands = session.slash_commands.get();
            for command in provider_commands {
                if query.is_empty() || command.name.to_ascii_lowercase().contains(&query) {
                    if names.iter().any(|name| name.eq_ignore_ascii_case(&command.name)) {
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
                if items.len() >= 12 {
                    break;
                }
            }
            items.truncate(12);
            items
        }
    }
}

fn apply_suggestion(
    draft_sig: Signal<ComposerDraft>,
    trigger: &Trigger,
    replacement: &str,
    input_ref: ElementRef,
) {
    let draft = draft_sig.get();
    let (text, caret) = draft_model::apply_trigger(&draft.text, trigger, replacement);
    draft_sig.update(|draft| {
        draft.text = text;
        draft.caret = caret;
    });
    input_ref.set_selection(caret, caret);
    input_ref.focus();
}

fn handle_submit(
    store: Store,
    session: SessionModel,
    draft_sig: Signal<ComposerDraft>,
    model_open: Signal<bool>,
    highlight: Signal<usize>,
    dismissed: Signal<bool>,
    input_ref: ElementRef,
) {
    let draft = draft_sig.get();
    if draft.is_empty() {
        return;
    }
    if let Some(trigger) = draft_model::detect_trigger(&draft.text, draft.caret) {
        if !dismissed.get() {
            let items = suggestion_items(store, session, &trigger);
            if !items.is_empty() {
                let exact_command = trigger.kind == TriggerKind::Slash
                    && draft.text[..trigger.start_byte].trim().is_empty()
                    && items.iter().any(|item| {
                        matches!(item, Suggestion::Command { name, .. } if name.eq_ignore_ascii_case(&trigger.query))
                    });
                if exact_command {
                    if draft.attachments.is_empty()
                        && trigger.query.eq_ignore_ascii_case("model")
                    {
                        draft_sig.update(|draft| {
                            draft.text.clear();
                            draft.caret = 0;
                        });
                        store.ensure_models_loaded(session.id);
                        model_open.set(true);
                        input_ref.focus();
                        return;
                    }
                    store.send_composer();
                    return;
                }
                let index = highlight.get().min(items.len() - 1);
                let replacement = items[index].replacement();
                apply_suggestion(draft_sig, &trigger, &replacement, input_ref);
                return;
            }
        }
    }
    if draft.attachments.is_empty() {
        if let Some((name, _args)) = draft_model::parse_leading_slash(&draft.text) {
            if name.eq_ignore_ascii_case("model") {
                draft_sig.update(|draft| {
                    draft.text.clear();
                    draft.caret = 0;
                });
                store.ensure_models_loaded(session.id);
                model_open.set(true);
                input_ref.focus();
                return;
            }
        }
    }
    store.send_composer();
}

fn input_card(
    store: Store,
    session: SessionModel,
    git: Option<Signal<Option<GitCheckout>>>,
) -> impl IntoElement {
    let draft_sig = session.draft;
    let height = signal(px(0.0));
    let agent_open = signal(false);
    let model_open = signal(false);
    let effort_open = signal(false);
    let permission_open = signal(false);
    // Opening the standalone Settings window closes any composer menu left open
    // in the main window.
    effect(move || {
        if store.settings_open_signal().get() {
            agent_open.set(false);
            model_open.set(false);
            effort_open.set(false);
            permission_open.set(false);
        }
    });
    let highlight = signal(0usize);
    let dismissed = signal(false);
    let notice = signal(Option::<String>::None);
    let drag_active = signal(false);
    let input_ref = element_ref();
    let status = move || session.meta.get().status;
    view()
        .test_id("composer-card")
        .w_full()
        .rounded(px(24.0))
        .clip_path(ClipInset::new().rounded(px(24.0)))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || {
            if drag_active.get() {
                theme().primary
            } else {
                theme().border.opacity(0.45)
            }
        })
        .bg(move || theme().card)
        .flex_col()
        .on_file_drag_enter(move |_event: &FileDragEvent| {
            drag_active.set(true);
        })
        .on_file_drag_leave(move || {
            drag_active.set(false);
        })
        .on_file_drop(move |event: &FileDropEvent| {
            drag_active.set(false);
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
                .child(trigger_menu(
                    store,
                    session,
                    draft_sig,
                    highlight,
                    dismissed,
                    input_ref,
                ))
                .child(when(
                    move || drag_active.get(),
                    move || {
                        view()
                            .w_full()
                            .px(px(16.0))
                            .pt(px(8.0))
                            .child(
                                view()
                                    .w_full()
                                    .px(px(10.0))
                                    .py(px(8.0))
                                    .rounded(px(8.0))
                                    .border_1()
                                    .border_color(move || theme().primary.opacity(0.5))
                                    .bg(move || theme().accent)
                                    .child(
                                        text(move || {
                                            tr(
                                                "Drop files here to attach them",
                                                "将文件拖到此处以添加附件",
                                            )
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
                        view()
                            .w_full()
                            .px(px(16.0))
                            .pt(px(8.0))
                            .child(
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
                                .on_change(move |text: &str| {
                                    let next = text.to_owned();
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
                                    let draft = draft_sig.get();
                                    if dismissed.get() {
                                        return;
                                    }
                                    let Some(trigger) =
                                        draft_model::detect_trigger(&draft.text, draft.caret)
                                    else {
                                        return;
                                    };
                                    let count = suggestion_items(store, session, &trigger).len();
                                    if count == 0 {
                                        return;
                                    }
                                    match key {
                                        "ArrowDown" => {
                                            highlight.update(|index| *index = (*index + 1) % count);
                                        }
                                        "ArrowUp" => {
                                            highlight.update(|index| {
                                                *index = if *index == 0 { count - 1 } else { *index - 1 };
                                            });
                                        }
                                        "Escape" => dismissed.set(true),
                                        _ => {}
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
                                .placeholder(move || {
                                    let name = session.meta.with(|meta| meta.provider.display_name());
                                    if chinese() {
                                        format!("向 {name} 发送消息…（Enter 发送，Shift+Enter 换行）")
                                    } else {
                                        format!("Message {name}… (Enter to send, Shift+Enter for a new line)")
                                    }
                                })
                                .label(move || {
                                    let name = session.meta.with(|meta| meta.provider.display_name());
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
                                .text_size(px(14.0))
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
                                        model_open,
                                        highlight,
                                        dismissed,
                                        input_ref,
                                    );
                                }),
                        ),
                ),
        )
        // Controls row: attach and permissions on the left; agent/model/effort
        // and send/stop right-aligned together.
        .child(
            view()
                .w_full()
                .px(px(14.0))
                .pt(px(8.0))
                .pb(px(12.0))
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(attach_button(store, session, notice))
                .child(when(
                    move || {
                        let kind = session.meta.with(|meta| meta.provider);
                        provider::provider(kind).permission_modes().len() > 1
                    },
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
                        .child(when(
                            move || !session.meta.with(|meta| meta.started),
                            move || agent_select(store, session, agent_open),
                        ))
                        .child(model_select(store, session, model_open))
                        .child(when(
                            move || {
                                session.effort.with(|state| !state.options.is_empty())
                                    || !session.models_loaded.get()
                            },
                            move || effort_select(store, session, effort_open),
                        ))
                        .child(
                            when(
                                move || status() == SessionStatus::Idle,
                                move || send_button(store, session),
                            )
                            .otherwise(move || stop_button(store)),
                        ),
                ),
        )
        // Status strip: Git branch bottom-left, context usage bottom-right.
        .child(status_strip(session, git))
}

const DEFAULT_EFFORT_VALUE: &str = "__default__";

fn send_button(store: Store, session: SessionModel) -> impl IntoElement {
    let enabled = move || !session.draft.with(ComposerDraft::is_empty);
    button()
        .test_id("composer-send")
        .accessibility_label(move || Some(SharedString::from(tr("Send", "发送"))))
        .disabled(move || !enabled())
        .flex_none()
        .w(px(34.0))
        .h(px(34.0))
        .rounded_full()
        .border_curve(BorderCurve::Circular)
        .items_center()
        .justify_center()
        .bg(move || {
            if enabled() {
                theme().primary.opacity(0.90)
            } else {
                theme().foreground.opacity(0.07)
            }
        })
        .opacity(move || if enabled() { 1.0_f32 } else { 0.55_f32 })
        .hover(|s| s.opacity(0.88))
        .active(|s| s.opacity(0.75))
        .cursor_pointer()
        .on_press(move || {
            store.send_composer();
        })
        .child(
            view()
                .text_color(move || {
                    if enabled() {
                        theme().primary_foreground
                    } else {
                        theme().muted_foreground
                    }
                })
                .child(
                    svg(ImageSrc::svg_markup(SEND_ICON))
                        .flex_none()
                        .w(px(16.0))
                        .h(px(16.0)),
                ),
        )
}

fn stop_button(store: Store) -> impl IntoElement {
    button()
        .test_id("composer-stop")
        .accessibility_label(move || Some(SharedString::from(tr("Stop", "停止"))))
        .flex_none()
        .px(px(18.0))
        .h(px(34.0))
        .rounded_full()
        .border_curve(BorderCurve::Circular)
        .border_1()
        .border_color(move || theme().border.opacity(0.30))
        .bg(move || theme().foreground.opacity(0.04))
        .items_center()
        .justify_center()
        .active(|s| s.opacity(0.7))
        .cursor_pointer()
        .on_press(move || store.stop_active())
        .child(
            text(move || tr("Stop", "停止"))
                .text_size(px(13.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().foreground),
        )
}