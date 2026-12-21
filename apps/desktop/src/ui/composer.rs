//! Bottom composer: permission approval bar, input card, agent/model
//! selectors, send/stop controls and the workspace status strip (Git branch
//! on the left, context usage on the right).

use std::path::PathBuf;
use std::time::Duration;

use nsh_base::theme;
use nsh_base::tooltip;
use nsh_base::{SelectEntry, SelectEvent, SelectItem, button, select};
use nsh_core::element::{ImageSrc, input, svg};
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
        // Input area + menus + attachments.
        .child(
            view()
                .w_full()
                .px(px(16.0))
                .pt(px(8.0))
                .pb(px(8.0))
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
                            .mb(px(8.0))
                            .px(px(10.0))
                            .py(px(8.0))
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(move || theme().primary.opacity(0.5))
                            .bg(move || theme().accent)
                            .child(
                                text(move || tr("Drop files here to attach them", "将文件拖到此处以添加附件"))
                                    .text_size(px(12.0))
                                    .text_color(move || theme().foreground),
                            )
                    },
                ))
                .child(attachment_strip(store, draft_sig))
                .child(when(
                    move || notice.get().is_some(),
                    move || {
                        text(move || notice.get().unwrap_or_default())
                            .w_full()
                            .pb(px(8.0))
                            .role(AccessibilityRole::Alert)
                            .accessibility_live_region(|| LiveRegion::Assertive)
                            .text_size(px(11.0))
                            .text_color(move || theme().destructive)
                    },
                ))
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
                        .h(move || height.get().min(px(180.0)).max(px(22.0)) + px(8.0))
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

fn tooltip_bubble(label: impl Fn() -> String + 'static) -> impl IntoElement {
    view()
        .px(px(9.0))
        .py(px(6.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(
            text(move || label())
                .text_size(px(11.0))
                .text_color(move || theme().foreground),
        )
}

fn attach_button(
    store: Store,
    session: SessionModel,
    notice: Signal<Option<String>>,
) -> impl IntoElement {
    let draft_sig = session.draft;
    button()
        .test_id("composer-attach")
        .accessibility_label(move || Some(SharedString::from(tr("Attach files", "添加文件"))))
        .flex_none()
        .w(px(26.0))
        .h(px(26.0))
        .rounded(px(7.0))
        .items_center()
        .justify_center()
        .cursor_pointer()
        .active(|s| s.opacity(0.65))
        .tooltip(tooltip().child(tooltip_bubble(move || tr("Attach files", "添加文件"))))
        .on_press(move || {
            spawn(async move {
                let dialog = OpenDialog::files()
                    .multiple(true)
                    .title(tr("Attach Files", "添加文件"));
                match pick_paths(dialog).await {
                    Ok(Some(paths)) => {
                        let workspace = active_workspace_path(store);
                        let mut errors = Vec::new();
                        draft_sig.update(|draft| {
                            for path in paths {
                                if let Err(error) =
                                    draft_model::add_path(draft, &workspace, &path)
                                {
                                    errors.push(error);
                                }
                            }
                        });
                        if !errors.is_empty() {
                            notice.set(Some(errors.join(" ")));
                        }
                    }
                    Ok(None) => {}
                    Err(error) => {
                        notice.set(Some(if chinese() {
                            format!("无法打开文件选择器：{error}")
                        } else {
                            format!("Couldn't open the file picker: {error}")
                        }));
                    }
                }
            });
        })
        .child(
            view()
                .text_color(move || theme().muted_foreground)
                .child(icon(PAPERCLIP_ICON)),
        )
}

fn trigger_menu(
    store: Store,
    session: SessionModel,
    draft_sig: Signal<ComposerDraft>,
    highlight: Signal<usize>,
    dismissed: Signal<bool>,
    input_ref: ElementRef,
) -> impl IntoElement {
    dynamic(move || {
        if dismissed.get() {
            return view().into_element();
        }
        let draft = draft_sig.get();
        let Some(trigger) = draft_model::detect_trigger(&draft.text, draft.caret) else {
            return view().into_element();
        };
        let items = suggestion_items(store, session, &trigger);
        if items.is_empty() {
            return view().into_element();
        }
        let selected = highlight.get().min(items.len() - 1);
        let mut list = view().w_full().flex_col().gap(px(2.0));
        for (index, item) in items.into_iter().enumerate() {
            let is_selected = index == selected;
            let (label, detail, test_id) = match &item {
                Suggestion::Mention(path) => (
                    draft_model::format_mention(path),
                    String::new(),
                    format!("trigger-option-{index}"),
                ),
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
                    format!("trigger-option-{index}"),
                ),
            };
            let replacement = item.replacement();
            let trigger_for_press = trigger.clone();
            let option_label = if detail.is_empty() {
                label.clone()
            } else {
                format!("{label} — {detail}")
            };
            list = list.child(
                button()
                    .test_id(&test_id)
                    .selected(is_selected)
                    .accessibility_label(move || Some(SharedString::from(option_label.clone())))
                    .w_full()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(8.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .bg(move || {
                        if is_selected {
                            theme().accent
                        } else {
                            AdaptiveColor::TRANSPARENT
                        }
                    })
                    .active(|s| s.opacity(0.7))
                    .cursor_pointer()
                    .on_press(move || {
                        apply_suggestion(
                            draft_sig,
                            &trigger_for_press,
                            &replacement,
                            input_ref,
                        );
                        dismissed.set(false);
                    })
                    .child(
                        text(label)
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(move || theme().foreground)
                            .truncate(),
                    )
                    .child(
                        text(detail)
                            .flex_1()
                            .text_size(px(11.0))
                            .text_color(move || theme().muted_foreground)
                            .truncate(),
                    ),
            );
        }
        view()
            .test_id("composer-trigger-menu")
            .w_full()
            .pb(px(8.0))
            .child(menu_panel(list))
            .into_element()
    })
}

fn attachment_strip(store: Store, draft_sig: Signal<ComposerDraft>) -> impl IntoElement {
    dynamic(move || {
        let draft = draft_sig.get();
        if draft.attachments.is_empty() {
            return view().into_element();
        }
        let mut row = view()
            .test_id("composer-attachments")
            .w_full()
            .pb(px(8.0))
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(6.0));
        for attachment in draft.attachments {
            row = row.child(attachment_chip(store, draft_sig, attachment));
        }
        row.into_element()
    })
}

fn attachment_chip(
    store: Store,
    draft_sig: Signal<ComposerDraft>,
    attachment: Attachment,
) -> impl IntoElement {
    let id = attachment.id;
    let thumb: AnyElement = if attachment.kind == AttachmentKind::Image {
        if let Some(uri) = attachment.preview_uri() {
            let src = uri.clone();
            let alt = attachment.name.clone();
            let alt_for_press = alt.clone();
            let accessibility = format!("{} {}", tr("Preview image", "预览图片"), attachment.name);
            button()
                .test_id(&format!("attachment-preview-{id}"))
                .accessibility_label(move || Some(SharedString::from(accessibility.clone())))
                .flex_none()
                .w(px(44.0))
                .h(px(44.0))
                .rounded(px(6.0))
                .overflow_hidden()
                .cursor_pointer()
                .active(|s| s.opacity(0.75))
                .on_press(move || store.open_image_preview(src.clone(), alt_for_press.clone()))
                .child(
                    image(uri)
                        .w_full()
                        .h_full()
                        .object_fit(ResizeMode::Cover)
                        .accessible(true)
                        .label(alt),
                )
                .into_element()
        } else {
            view()
                .flex_none()
                .w(px(44.0))
                .h(px(44.0))
                .rounded(px(6.0))
                .bg(move || theme().muted)
                .items_center()
                .justify_center()
                .child(icon(FILE_ICON))
                .into_element()
        }
    } else {
        view()
            .flex_none()
            .w(px(44.0))
            .h(px(44.0))
            .rounded(px(6.0))
            .bg(move || theme().muted)
            .items_center()
            .justify_center()
            .child(icon(FILE_ICON))
            .into_element()
    };
    let name = attachment.name;
    let name_for_label = name.clone();
    let size = draft_model::format_size(attachment.size);
    view()
        .test_id(&format!("attachment-chip-{id}"))
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().background)
        .p(px(4.0))
        .pr(px(6.0))
        .child(thumb)
        .child(
            view()
                .flex_col()
                .child(
                    text(name)
                        .max_w(px(120.0))
                        .text_size(px(11.0))
                        .text_color(move || theme().foreground)
                        .truncate(),
                )
                .child(
                    text(size)
                        .text_size(px(10.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            button()
                .test_id(&format!("attachment-remove-{id}"))
                .accessibility_label({
                    let name = name_for_label;
                    move || {
                        Some(SharedString::from(format!(
                            "{} {name}",
                            tr("Remove attachment", "移除附件")
                        )))
                    }
                })
                .px(px(4.0))
                .rounded(px(4.0))
                .cursor_pointer()
                .active(|s| s.opacity(0.6))
                .on_press(move || {
                    draft_sig.update(|draft| draft.remove_attachment(id));
                })
                .child(
                    text("×")
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
}

fn menu_panel(content: impl IntoElement) -> impl IntoElement {
    view()
        .role(AccessibilityRole::Listbox)
        .w_full()
        .rounded(px(10.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().background)
        .px(px(5.0))
        .py(px(4.0))
        .child(content)
}

fn status_strip(
    session: SessionModel,
    git: Option<Signal<Option<GitCheckout>>>,
) -> impl IntoElement {
    view()
        .test_id("composer-status-strip")
        .w_full()
        .px(px(16.0))
        .py(px(9.0))
        .border_t_1()
        .border_t_color(move || theme().border.opacity(0.25))
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(git_chip(git))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(speed_chip(session))
                .child(context_chip(session)),
        )
}

/// Token generation speed from the session statistics.
fn speed_chip(session: SessionModel) -> impl IntoElement {
    let stats = session.stats;
    let meta = session.meta;
    when(
        move || {
            let snapshot = stats.get();
            snapshot.live_speed_tps.is_some() || snapshot.last_speed_tps.is_some()
        },
        move || {
            let live = move || stats.with(|snapshot| snapshot.live_speed_tps.is_some());
            view()
                .test_id("composer-token-speed")
                .accessible(true)
                .role(AccessibilityRole::Status)
                .label(move || token_speed_tooltip(&meta.get(), &stats.get()))
                .flex_none()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .text_color(move || {
                    if live() {
                        theme().primary
                    } else {
                        theme().muted_foreground
                    }
                })
                .tooltip(tooltip().child(
                    view()
                        .px(px(9.0))
                        .py(px(6.0))
                        .rounded(px(7.0))
                        .border_1()
                        .border_color(move || theme().border)
                        .bg(move || theme().card)
                        .child(
                            text(move || token_speed_tooltip(&meta.get(), &stats.get()))
                                .text_size(px(11.0))
                                .text_color(move || theme().foreground),
                        ),
                ))
                .child(
                    text(move || {
                        let snapshot = stats.get();
                        if let Some(tps) = snapshot.live_speed_tps {
                            format!("~{}", format_speed(tps))
                        } else if let Some(tps) = snapshot.last_speed_tps {
                            format_speed(tps)
                        } else {
                            String::new()
                        }
                    })
                    .text_size(px(11.0))
                    .text_color(move || {
                        if live() {
                            theme().primary
                        } else {
                            theme().muted_foreground
                        }
                    }),
                )
        },
    )
}

fn token_speed_tooltip(meta: &SessionMeta, stats: &SessionStats) -> String {
    let mut lines: Vec<String> = Vec::new();
    if let Some(tps) = stats.live_speed_tps {
        let tokens = stats.live_output_tokens.unwrap_or(0);
        lines.push(format!(
            "{}: ~{} · ~{} {}",
            tr("Generating", "生成中"),
            format_speed(tps),
            format_tokens(tokens),
            tr("tokens (estimated)", "tokens（估算）")
        ));
    } else if let Some(tps) = stats.last_speed_tps {
        let mut parts = vec![format_speed(tps)];
        if let Some(tokens) = stats.last_output_tokens {
            parts.push(format!(
                "{} {}",
                tokens,
                tr("output tokens", "输出 tokens")
            ));
        }
        if let Some(ms) = stats.last_generation_ms {
            parts.push(format!("{:.1}s", ms as f64 / 1000.0));
        }
        lines.push(format!(
            "{}: {}",
            tr("Last turn", "上一轮"),
            parts.join(" · ")
        ));
    }
    if let Some(avg) = stats.average_speed_tps() {
        lines.push(format!(
            "{}: {} · {} {}",
            tr("Average", "平均速度"),
            format_speed(avg),
            stats.turns,
            tr("turns", "轮")
        ));
    }
    if stats.total_tokens() > 0 {
        let mut detail = Vec::new();
        if stats.input_tokens > 0 {
            detail.push(format!(
                "{} {}",
                format_tokens(stats.input_tokens),
                tr("in", "输入")
            ));
        }
        if stats.output_tokens > 0 {
            detail.push(format!(
                "{} {}",
                format_tokens(stats.output_tokens),
                tr("out", "输出")
            ));
        }
        let cached = stats.cache_read_tokens + stats.cache_creation_tokens;
        if cached > 0 {
            detail.push(format!(
                "{} {}",
                format_tokens(cached),
                tr("cached", "缓存")
            ));
        }
        let mut session = format!(
            "{} {}",
            format_tokens(stats.total_tokens()),
            tr("total tokens", "总 tokens")
        );
        if !detail.is_empty() {
            session.push_str(&format!(" ({})", detail.join(" · ")));
        }
        lines.push(format!("{}: {}", tr("Session", "本会话"), session));
    }
    if let Some(peak) = stats.peak_speed_tps {
        lines.push(format!("{}: {}", tr("Peak", "峰值"), format_speed(peak)));
    }
    if let Some(cost) = meta.cost_usd {
        lines.push(format!("{}: ${:.3}", tr("Cost", "费用"), cost));
    }
    if lines.is_empty() {
        lines.push(tr(
            "No token speed data yet — send a message to see it.",
            "暂无 token 速度数据——发送消息后即可查看。",
        ));
    }
    lines.join("\n")
}

/// Bottom-left Git branch / detached commit chip. Copies the branch name on
/// click and briefly shows a check mark.
fn git_chip(git: Option<Signal<Option<GitCheckout>>>) -> impl IntoElement {
    let copied = signal(false);
    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .child(when(
            move || git.is_some_and(|signal| signal.get().is_some()),
            move || {
                let signal = git.expect("checked by when");
                button()
                    .test_id("composer-git-branch")
                    .accessibility_label(move || {
                        Some(SharedString::from(if copied.get() {
                            tr("Branch copied", "分支已复制")
                        } else {
                            match signal.get() {
                                Some(checkout) => format!(
                                    "{} — {}",
                                    checkout.description(),
                                    tr("copy to clipboard", "复制到剪贴板")
                                ),
                                None => tr("Git branch", "Git 分支"),
                            }
                        }))
                    })
                    .min_w(px(0.0))
                    .flex_row()
                    .items_center()
                    .gap(px(5.0))
                    .cursor_pointer()
                    .active(|s| s.opacity(0.65))
                    .tooltip(tooltip().child(
                        view()
                            .px(px(9.0))
                            .py(px(6.0))
                            .rounded(px(7.0))
                            .border_1()
                            .border_color(move || theme().border)
                            .bg(move || theme().card)
                            .child(
                                text(move || match signal.get() {
                                    Some(checkout) => {
                                        format!(
                                            "{} · {}",
                                            checkout.description(),
                                            tr("Click to copy", "点击复制")
                                        )
                                    }
                                    None => String::new(),
                                })
                                .text_size(px(11.0))
                                .text_color(move || theme().foreground),
                            ),
                    ))
                    .on_press(move || {
                        if let Some(checkout) = signal.get_untracked() {
                            let _ = set_clipboard_text(checkout.copy_text());
                            copied.set(true);
                            set_timeout(Duration::from_millis(1200), move || copied.set(false));
                        }
                    })
                    .child(
                        view()
                            .flex_none()
                            .text_color(move || {
                                if copied.get() {
                                    theme().primary
                                } else {
                                    theme().muted_foreground
                                }
                            })
                            .child(
                                svg(move || {
                                    let detached = matches!(
                                        signal.get(),
                                        Some(GitCheckout::Detached(_))
                                    );
                                    ImageSrc::svg_markup(if copied.get() {
                                        CHECK_ICON
                                    } else if detached {
                                        COMMIT_ICON
                                    } else {
                                        GIT_BRANCH_ICON
                                    })
                                })
                                .flex_none()
                                .w(px(14.0))
                                .h(px(14.0)),
                            ),
                    )
                    .child(
                        text(move || {
                            if copied.get() {
                                tr("Copied", "已复制")
                            } else {
                                signal
                                    .get()
                                    .map(|checkout| checkout.label())
                                    .unwrap_or_default()
                            }
                        })
                        .min_w(px(0.0))
                        .text_size(px(11.0))
                        .text_color(move || {
                            if copied.get() {
                                theme().primary
                            } else {
                                theme().muted_foreground
                            }
                        })
                        .truncate(),
                    )
            },
        ))
}

/// Bottom-right context usage: small progress ring + percentage, with a
/// tooltip showing used / window tokens. Unknown usage shows an em dash
/// instead of a misleading 0%.
fn context_chip(session: SessionModel) -> impl IntoElement {
    let meta = move || session.meta.get();
    let pct = move || context_percent(&meta());
    let color = move || match pct() {
        Some(pct) if pct >= 90 => theme().destructive,
        Some(pct) if pct >= 70 => theme().chart_2,
        _ => theme().muted_foreground,
    };
    view()
        .test_id("composer-context-usage")
        .accessible(true)
        .role(AccessibilityRole::Status)
        .label(move || context_tooltip(&meta()))
        .flex_none()
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .text_color(color)
        .tooltip(tooltip().child(
            view()
                .px(px(9.0))
                .py(px(6.0))
                .rounded(px(7.0))
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().card)
                .child(
                    text(move || context_tooltip(&meta()))
                        .text_size(px(11.0))
                        .text_color(move || theme().foreground),
                ),
        ))
        .child(
            svg(move || ImageSrc::svg_markup(&context_ring_markup(pct())))
                .flex_none()
                .w(px(14.0))
                .h(px(14.0)),
        )
        .child(
            text(move || match pct() {
                Some(pct) => format!("{pct}%"),
                None => "—".to_owned(),
            })
            .text_size(px(11.0))
            .text_color(color),
        )
}

fn context_percent(meta: &SessionMeta) -> Option<u8> {
    let tokens = meta.context_tokens?;
    let window = meta.context_window.filter(|window| *window > 0)?;
    let pct = ((tokens as f64 / window as f64) * 100.0).round();
    Some(pct.clamp(0.0, 100.0) as u8)
}

fn context_tooltip(meta: &SessionMeta) -> String {
    match (meta.context_tokens, meta.context_window.filter(|w| *w > 0)) {
        (Some(tokens), Some(window)) => {
            let pct = context_percent(meta).unwrap_or(0);
            format!(
                "{} {} / {} tokens ({pct}%)",
                tr("Context", "上下文"),
                format_tokens(tokens),
                format_tokens(window)
            )
        }
        (Some(tokens), None) => {
            format!(
                "{} ~{} tokens · {}",
                tr("Context", "上下文"),
                format_tokens(tokens),
                tr("window size unknown", "窗口大小未知")
            )
        }
        _ => tr(
            "No context data yet — send a message to see it",
            "暂无上下文数据——发送消息后即可查看",
        ),
    }
}

fn context_ring_markup(pct: Option<u8>) -> String {
    const CENTER: f32 = 7.0;
    const RADIUS: f32 = 5.2;
    let circumference = 2.0 * std::f32::consts::PI * RADIUS;
    let filled = circumference * f32::from(pct.unwrap_or(0).min(100)) / 100.0;
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 14 14"><circle cx="{CENTER}" cy="{CENTER}" r="{RADIUS}" fill="none" stroke="currentColor" stroke-opacity="0.22" stroke-width="1.8"/><circle cx="{CENTER}" cy="{CENTER}" r="{RADIUS}" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-dasharray="{filled:.2} {:.2}" transform="rotate(-90 {CENTER} {CENTER})"/></svg>"#,
        (circumference - filled).max(0.0)
    )
}

/// Agent selector shown only before the first message: the agent is locked
/// once a session starts.
fn agent_select(store: Store, session: SessionModel, open: Signal<bool>) -> impl IntoElement {
    select()
        .items(move || {
            store
                .agents_signal()
                .get()
                .into_iter()
                .filter(|status| status.selectable())
                .map(|status| SelectItem::new(status.kind.as_str(), status.kind.display_name()))
                .collect::<Vec<_>>()
        })
        .value(move || {
            Some(SharedString::from(
                session.meta.with(|meta| meta.provider.as_str()),
            ))
        })
        .open(move || Some(open.get()))
        .on_open_change(move |event: &SelectEvent| {
            if let SelectEvent::OpenChange(next, _) = event {
                open.set(*next);
            }
        })
        .on_change(move |value: &Option<SharedString>| {
            if let Some(kind) = value.as_deref().and_then(ProviderKind::from_name) {
                store.set_session_provider(session.id, kind);
            }
        })
        .accessibility_label(move || {
            Some(SharedString::from(format!(
                "{}: {}",
                tr("Agent", "智能体"),
                session.meta.with(|meta| meta.provider.display_name())
            )))
        })
        .item_class("rounded-[6px] focus:bg-accent")
        .popup_style(|s| {
            s.p(px(4.0))
                .rounded(px(12.0))
                .min_w(px(200.0))
                .border_1()
                .border_color(theme().border.opacity(0.45))
                .bg(theme().card.opacity(0.96))
        })
        .empty(
            view().px(px(10.0)).py(px(10.0)).child(
                text(move || {
                    tr(
                        "No agents available. Check Settings.",
                        "没有可用的智能体，请检查设置。",
                    )
                })
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground),
            ),
        )
        .render_item(move |entry: &SelectEntry| {
            let Some(kind) = ProviderKind::from_name(&entry.value) else {
                return text(entry.title.clone()).into_element();
            };
            agent_option(session, kind)
        })
        .trigger(agent_trigger(session))
}

fn agent_trigger(session: SessionModel) -> impl IntoElement {
    view()
        .test_id("agent-select")
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(10.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.30))
        .bg(move || theme().foreground.opacity(0.05))
        .hover(|s| s.bg(move || theme().foreground.opacity(0.10)))
        .transition_colors()
        .active(|s| s.opacity(0.7))
        .cursor_pointer()
        .child(dynamic(move || {
            let kind = session.meta.with(|meta| meta.provider);
            svg(ImageSrc::svg_markup(provider_icon(kind)))
                .flex_none()
                .w(px(15.0))
                .h(px(15.0))
                .into_element()
        }))
        .child(
            text(move || {
                format!(
                    "{}: {} ▾",
                    tr("Agent", "智能体"),
                    session.meta.with(|meta| meta.provider.display_name())
                )
            })
            .text_size(px(12.0))
            .text_color(move || theme().foreground)
            .truncate(),
        )
}

fn agent_option(session: SessionModel, kind: ProviderKind) -> AnyElement {
    let is_current = move || session.meta.with(|meta| meta.provider == kind);
    view()
        .test_id(match kind {
            ProviderKind::Claude => "agent-option-claude",
            ProviderKind::Pi => "agent-option-pi",
            ProviderKind::Codex => "agent-option-codex",
            ProviderKind::Qoder => "agent-option-qoder",
            ProviderKind::CodeBuddy => "agent-option-codebuddy",
        })
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .bg(move || {
            if is_current() {
                theme().accent
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .cursor_pointer()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    svg(ImageSrc::svg_markup(provider_icon(kind)))
                        .flex_none()
                        .w(px(15.0))
                        .h(px(15.0)),
                )
                .child(text(kind.display_name()).text_size(px(13.0))),
        )
        .child(
            text(move || if is_current() { "✓" } else { "" })
                .text_size(px(12.0))
                .text_color(move || theme().primary),
        )
        .into_element()
}

fn permission_mode_label(mode: PermissionMode) -> String {
    match mode {
        PermissionMode::Ask => tr("Ask for approval", "询问审批"),
        PermissionMode::FullAccess => tr("Full access", "完全访问"),
    }
}

fn permission_mode_description(mode: PermissionMode) -> String {
    match mode {
        PermissionMode::Ask => tr(
            "Approve tools before they run",
            "工具运行前需要确认",
        ),
        PermissionMode::FullAccess => tr(
            "Run tools without asking for approval",
            "自动允许工具调用，不再询问",
        ),
    }
}

fn permission_select(store: Store, session: SessionModel, open: Signal<bool>) -> impl IntoElement {
    select()
        .items(move || {
            let kind = session.meta.with(|meta| meta.provider);
            provider::provider(kind)
                .permission_modes()
                .iter()
                .copied()
                .map(|mode| SelectItem::new(mode.as_str(), permission_mode_label(mode)))
                .collect::<Vec<_>>()
        })
        .value(move || {
            Some(SharedString::from(
                session.meta.with(|meta| meta.permission_mode.as_str()),
            ))
        })
        .open(move || Some(open.get()))
        .on_open_change(move |event: &SelectEvent| {
            if let SelectEvent::OpenChange(next, _) = event {
                open.set(*next);
            }
        })
        .on_change(move |value: &Option<SharedString>| {
            if let Some(mode) = value.as_deref().and_then(PermissionMode::from_name) {
                store.request_session_permission_mode(session.id, mode);
            }
        })
        .accessibility_label(move || {
            Some(SharedString::from(format!(
                "{}: {}",
                tr("Permissions", "权限"),
                permission_mode_label(session.meta.with(|meta| meta.permission_mode))
            )))
        })
        .item_class("rounded-[6px] focus:bg-accent")
        .popup_style(|s| {
            s.p(px(4.0))
                .rounded(px(12.0))
                .min_w(px(240.0))
                .border_1()
                .border_color(theme().border.opacity(0.45))
                .bg(theme().card.opacity(0.96))
        })
        .render_item(move |entry: &SelectEntry| {
            match PermissionMode::from_name(&entry.value) {
                Some(mode) => permission_option(session, mode),
                None => text(entry.title.clone()).into_element(),
            }
        })
        .trigger(
            view()
                .test_id("permission-select")
                .min_w(px(0.0))
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(10.0))
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .border_color(move || theme().border.opacity(0.30))
                .bg(move || theme().foreground.opacity(0.05))
                .hover(|s| s.bg(move || theme().foreground.opacity(0.10)))
                .transition_colors()
                .active(|s| s.opacity(0.7))
                .cursor_pointer()
                .child(
                    text(move || {
                        format!(
                            "{}: {} ▾",
                            tr("Permissions", "权限"),
                            permission_mode_label(session.meta.with(|meta| meta.permission_mode))
                        )
                    })
                    .text_size(px(12.0))
                    .text_color(move || match session.meta.with(|meta| meta.permission_mode) {
                        PermissionMode::FullAccess => theme().destructive,
                        PermissionMode::Ask => theme().foreground,
                    })
                    .truncate(),
                ),
        )
}

fn permission_option(session: SessionModel, mode: PermissionMode) -> AnyElement {
    let test_id = format!("permission-option-{}", mode.as_str());
    view()
        .test_id(&test_id)
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .bg(move || {
            if session.meta.with(|meta| meta.permission_mode == mode) {
                theme().accent
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .cursor_pointer()
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_col()
                .child(
                    text(permission_mode_label(mode))
                        .text_size(px(13.0))
                        .text_color(move || match mode {
                            PermissionMode::FullAccess => theme().destructive,
                            PermissionMode::Ask => theme().foreground,
                        }),
                )
                .child(
                    text(permission_mode_description(mode))
                        .text_size(px(11.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            text(move || {
                if session.meta.with(|meta| meta.permission_mode == mode) {
                    "✓"
                } else {
                    ""
                }
            })
            .text_size(px(12.0))
            .text_color(move || theme().primary),
        )
        .into_element()
}

fn effort_label(id: &str, fallback: &str) -> String {
    match id {
        "off" | "none" | "disabled" => tr("Off", "关闭"),
        "enabled" => tr("Default", "默认"),
        "minimal" => tr("Minimal", "极简"),
        "low" => tr("Low", "低"),
        "medium" => tr("Medium", "中"),
        "high" => tr("High", "高"),
        "xhigh" => tr("Extra high", "超高"),
        "max" => tr("Max", "最高"),
        _ if !fallback.is_empty() => fallback.to_owned(),
        _ => id.to_owned(),
    }
}

fn selected_effort_label(state: &EffortState) -> String {
    match &state.selected {
        Some(id) => state
            .options
            .iter()
            .find(|option| option.id == *id)
            .map(|option| effort_label(&option.id, &option.label))
            .unwrap_or_else(|| effort_label(id, id)),
        None => tr("Default", "默认"),
    }
}

const DEFAULT_EFFORT_VALUE: &str = "__default__";

fn effort_select(store: Store, session: SessionModel, open: Signal<bool>) -> impl IntoElement {
    let effort = session.effort;
    select()
        .items(move || {
            let state = effort.get();
            let mut items = Vec::new();
            if state.allow_default {
                items.push(SelectItem::new(
                    DEFAULT_EFFORT_VALUE,
                    tr("Default", "默认"),
                ));
            }
            items.extend(state.options.into_iter().map(|option| {
                let label = effort_label(&option.id, &option.label);
                SelectItem::new(option.id, label)
            }));
            items
        })
        .value(move || {
            effort.with(|state| match &state.selected {
                Some(id) => Some(SharedString::from(id.clone())),
                None if state.allow_default => Some(SharedString::from(DEFAULT_EFFORT_VALUE)),
                None => None,
            })
        })
        .open(move || Some(open.get()))
        .on_open_change(move |event: &SelectEvent| {
            if let SelectEvent::OpenChange(next, _) = event {
                open.set(*next);
                if *next && effort.with(|state| state.options.is_empty()) {
                    store.ensure_models_loaded(session.id);
                }
            }
        })
        .on_change(move |value: &Option<SharedString>| {
            let next = match value.as_deref() {
                Some(DEFAULT_EFFORT_VALUE) | None => None,
                Some(id) => Some(id.to_owned()),
            };
            store.set_session_effort(session.id, next);
        })
        .accessibility_label(move || {
            Some(SharedString::from(format!(
                "{}: {}",
                tr("Thinking", "思考程度"),
                selected_effort_label(&effort.get())
            )))
        })
        .item_class("rounded-[6px] focus:bg-accent")
        .popup_style(|s| {
            s.p(px(4.0))
                .rounded(px(12.0))
                .min_w(px(160.0))
                .border_1()
                .border_color(theme().border.opacity(0.45))
                .bg(theme().card.opacity(0.96))
        })
        .empty(view().px(px(10.0)).py(px(10.0)).child(
            text(move || {
                if session.models_loaded.get() {
                    tr(
                        "No thinking effort options for this model",
                        "当前模型没有思考程度选项",
                    )
                } else {
                    tr("Loading effort levels…", "正在加载思考程度…")
                }
            })
            .text_size(px(12.5))
            .text_color(move || theme().muted_foreground),
        ))
        .render_item(move |entry: &SelectEntry| {
            let value = if entry.value.as_ref() == DEFAULT_EFFORT_VALUE {
                None
            } else {
                Some(entry.value.to_string())
            };
            effort_option(session, value, entry.title.to_string())
        })
        .trigger(
            view()
                .test_id("effort-select")
                .min_w(px(0.0))
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(10.0))
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .border_color(move || theme().border.opacity(0.30))
                .bg(move || theme().foreground.opacity(0.05))
                .hover(|s| s.bg(move || theme().foreground.opacity(0.10)))
                .transition_colors()
                .active(|s| s.opacity(0.7))
                .cursor_pointer()
                .child(
                    text(move || {
                        format!(
                            "{}: {} ▾",
                            tr("Thinking", "思考程度"),
                            selected_effort_label(&effort.get())
                        )
                    })
                    .text_size(px(12.0))
                    .text_color(move || theme().foreground)
                    .truncate(),
                ),
        )
}

fn effort_option(session: SessionModel, value: Option<String>, label: String) -> AnyElement {
    let test_id = match &value {
        Some(id) => format!("effort-option-{id}"),
        None => "effort-option-default".to_owned(),
    };
    let value_bg = value.clone();
    let value_check = value;
    view()
        .test_id(&test_id)
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .bg(move || {
            if session.effort.with(|state| state.selected == value_bg) {
                theme().accent
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .cursor_pointer()
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || theme().foreground),
        )
        .child(
            text(move || {
                if session.effort.with(|state| state.selected == value_check) {
                    "✓"
                } else {
                    ""
                }
            })
            .text_size(px(12.0))
            .text_color(move || theme().primary),
        )
        .into_element()
}

fn model_select(store: Store, session: SessionModel, open: Signal<bool>) -> impl IntoElement {
    select()
        .items(move || {
            session
                .models
                .get()
                .into_iter()
                .map(|model| {
                    let title = match model.provider.clone().filter(|provider| !provider.is_empty()) {
                        Some(provider) => format!("{} ({provider})", model.name),
                        None => model.name.clone(),
                    };
                    SelectItem::new(model.key(), title)
                })
                .collect::<Vec<_>>()
        })
        .value(move || {
            let current = session.meta.get().model;
            let current = current?;
            session
                .models
                .get()
                .into_iter()
                .find(|option| same_model(&current, option))
                .map(|option| SharedString::from(option.key()))
        })
        .open(move || Some(open.get()))
        .on_open_change(move |event: &SelectEvent| {
            if let SelectEvent::OpenChange(next, _) = event {
                open.set(*next);
                if *next {
                    store.ensure_models_loaded(session.id);
                }
            }
        })
        .on_change(move |value: &Option<SharedString>| {
            let Some(key) = value.as_deref() else {
                return;
            };
            if let Some(model) = session
                .models
                .get()
                .into_iter()
                .find(|model| model.key() == key)
            {
                store.set_session_model(session.id, model);
            }
        })
        .accessibility_label(move || {
            Some(SharedString::from(format!(
                "{}: {}",
                tr("Model", "模型"),
                current_model_label(session)
            )))
        })
        .item_class("rounded-[6px] focus:bg-accent")
        .popup_style(|s| {
            s.p(px(4.0))
                .rounded(px(12.0))
                .min_w(px(240.0))
                .border_1()
                .border_color(theme().border.opacity(0.45))
                .bg(theme().card.opacity(0.96))
        })
        .empty(view().px(px(10.0)).py(px(10.0)).child(
            text(move || {
                if session.models_loaded.get() {
                    tr("No models available", "暂无可用模型")
                } else {
                    tr("Loading models…", "正在加载模型…")
                }
            })
            .text_size(px(12.5))
            .text_color(move || theme().muted_foreground),
        ))
        .render_item(move |entry: &SelectEntry| {
            let model = session
                .models
                .get()
                .into_iter()
                .find(|model| model.key() == entry.value.as_ref());
            match model {
                Some(model) => model_option(session, model),
                None => text(entry.title.clone()).into_element(),
            }
        })
        .trigger(
            view()
                .test_id("model-select")
                .min_w(px(0.0))
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(10.0))
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .border_color(move || theme().border.opacity(0.30))
                .bg(move || theme().foreground.opacity(0.05))
                .hover(|s| s.bg(move || theme().foreground.opacity(0.10)))
                .transition_colors()
                .active(|s| s.opacity(0.7))
                .cursor_pointer()
                .child(
                    view().child(
                        text(move || {
                            format!(
                                "{}: {}",
                                tr("Model", "模型"),
                                current_model_label(session)
                            )
                        })
                        .text_size(px(12.0))
                        .text_color(move || theme().foreground)
                        .truncate(),
                    ),
                ),
        )
}

fn model_option(session: SessionModel, model: ModelInfo) -> AnyElement {
    let option_bg = model.clone();
    let option_check = model.clone();
    let provider = model.provider.clone().unwrap_or_default();
    let mut row = view()
        .test_id(&format!("model-option-{}", model.key()))
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .bg(move || {
            if option_is_current(session, &option_bg) {
                theme().accent
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .cursor_pointer()
        .child(
            text(model.name.clone())
                .flex_1()
                .text_size(px(13.0))
                .text_color(move || theme().foreground)
                .truncate(),
        );
    if let Some(multiplier) = model.credit_multiplier.clone() {
        let label = multiplier.clone();
        row = row.child(
            view()
                .test_id(&format!("model-multiplier-{}", model.key()))
                .flex_none()
                .px(px(5.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(move || theme().foreground.opacity(0.06))
                .child(
                    text(move || label.clone())
                        .text_size(px(10.5))
                        .text_color(move || theme().muted_foreground),
                ),
        );
    }
    row.child(
        text(provider)
            .text_size(px(11.0))
            .text_color(move || theme().muted_foreground),
    )
    .child(
        text(move || {
            if option_is_current(session, &option_check) {
                "✓"
            } else {
                ""
            }
        })
        .text_size(px(12.0))
        .text_color(move || theme().primary),
    )
    .into_element()
}

fn option_is_current(session: SessionModel, option: &ModelInfo) -> bool {
    session
        .meta
        .with(|meta| meta.model.as_ref().is_some_and(|current| same_model(current, option)))
}

/// Whether `current` (the session's current/observed model) refers to `option`.
fn same_model(current: &ModelInfo, option: &ModelInfo) -> bool {
    current.same_model(option)
}

fn model_display_name(model: &ModelInfo) -> String {
    match &model.credit_multiplier {
        Some(multiplier) => format!("{} · {multiplier}", model.name),
        None => model.name.clone(),
    }
}

fn current_model_label(session: SessionModel) -> String {
    let meta = session.meta.get();
    let models = session.models.get();
    match &meta.model {
        Some(current) => models
            .iter()
            .find(|option| same_model(current, option))
            .map(model_display_name)
            .unwrap_or_else(|| model_display_name(current)),
        None => tr("Default", "默认"),
    }
}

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
