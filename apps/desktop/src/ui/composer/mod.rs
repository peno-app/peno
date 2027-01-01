//! Bottom composer: permission approval bar, input card, agent/model
//! selectors, send/stop controls and the workspace status strip (workspace
//! name and Git branch on the left, context usage on the right).

mod add_menu;
mod attachments;
mod prompts;
mod queue;
mod status;
mod suggestions;
pub(crate) mod voice;

use add_menu::add_menu;
use attachments::{attachment_strip, trigger_menu};
use queue::{outcome_notice, queue_panel};
use status::status_strip;

use crate::bridge::store;

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use nsh_base::theme;
use nsh_base::tooltip;
use nsh_base::{PopoverEvent, button, popover};
use nsh_core::AccessibilityValue;
use nsh_core::Checked;
use nsh_core::LiveRegion;
use nsh_core::element::{ImageSrc, input, svg};
use nsh_core::keymap::{OverFocused, When};
use nsh_core::picker::PickedStatus;
use nsh_core::prelude::*;

use crate::agent::events::{AttachmentKind, PermissionOption};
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
    GitCheckout, GitOperation, PendingPermission, PermissionDecision, PermissionKind, SendMode,
    SessionMeta, SessionModel, SessionStats, SessionStatus, Store, WorkspaceModel, WorktreeStatus,
    branch_choices,
};
use crate::ui::controls::{
    Button, ButtonTone, ControlSize, IconButton, IconButtonTone, RowButton, control_icon,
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

const BOLT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><path d="M14 2 4 14h7l-1 8 10-12h-7Z"/></svg>"#;
const CLOCK_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/></svg>"#;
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

fn read_only_state(store: Store, session: SessionModel) -> Memo<bool> {
    computed(move || {
        let meta = session.meta.get();
        meta.started
            && meta.status == SessionStatus::Idle
            && store.agents_signal().with(|agents| {
                agents
                    .iter()
                    .find(|agent| agent.kind == meta.provider)
                    .is_some_and(|agent| !store.is_status_selectable(agent))
            })
    })
}

/// Permission approval bar, mounted by the TSX composer shell.
pub fn composer_permission_bar() -> impl IntoElement {
    let store = store();
    view().child(dynamic(move || {
        let Some(session) = store.active_session() else {
            return view().into_element();
        };
        if session.permission.with(Option::is_none) {
            return view().into_element();
        }
        permission_bar(store, session).into_element()
    }))
}

/// Queue panel and voice notice banner, mounted by the TSX composer shell.
pub fn composer_queue_and_voice() -> impl IntoElement {
    let store = store();
    let notice = crate::bridge::composer::notice_signal();
    view()
        .flex_col()
        .gap_3()
        .child(dynamic(move || {
            let Some(session) = store.active_session() else {
                return view().into_element();
            };
            let read_only = read_only_state(store, session);
            if !session.queue.with(Vec::is_empty) || session.queue_paused.get() {
                return queue_panel(store, session, notice, read_only).into_element();
            }
            view().into_element()
        }))
        .child(when(
            move || store.voice_control().notice.with(Option::is_some),
            move || voice::voice_notice_banner(store.voice_control(), store),
        ))
}

/// Read-only card shown when the active agent is unavailable.
pub fn composer_read_only_card() -> impl IntoElement {
    let store = store();
    view().child(dynamic(move || {
        let Some(session) = store.active_session() else {
            return view().into_element();
        };
        if read_only_state(store, session).get() {
            read_only_card(store, session).into_element()
        } else {
            view().into_element()
        }
    }))
}

/// Add-attachment / skill / command menu, mounted by the TSX composer shell.
pub fn composer_add_menu(store: Store, session: SessionModel) -> impl IntoElement {
    add_menu(
        store,
        session,
        crate::bridge::composer::notice_signal(),
        crate::bridge::composer::input_ref(),
    )
}

/// Voice input controls, mounted by the TSX composer shell.
pub fn composer_voice_controls(store: Store, session: SessionModel) -> impl IntoElement {
    voice::voice_controls(
        store,
        session,
        store.voice_control(),
        crate::bridge::composer::input_ref(),
    )
}

/// Workspace/branch/context status strip, mounted by the TSX composer shell.
pub fn composer_status_strip() -> impl IntoElement {
    let store = store();
    view().child(dynamic(move || {
        let Some(session) = store.active_session() else {
            return view().into_element();
        };
        let workspace = store.active_workspace();
        let git = workspace.map(|workspace| workspace.git);
        status_strip(store, session, workspace, git).into_element()
    }))
}

/// Submits the draft from TSX with the shared suggestion signals.
pub fn submit_from_tsx() {
    let store = store();
    let Some(session) = store.active_session() else {
        return;
    };
    submit_with_signals(
        store,
        session,
        None,
        crate::bridge::composer::picker_open_signal(),
        crate::bridge::composer::highlight_signal(),
        crate::bridge::composer::dismissed_signal(),
        crate::bridge::composer::input_ref(),
        crate::bridge::composer::notice_signal(),
    );
}

/// Submits the draft from TSX with an explicit follow-up mode.
pub fn submit_mode_from_tsx(mode: Option<SendMode>) {
    let store = store();
    let Some(session) = store.active_session() else {
        return;
    };
    submit_with_signals(
        store,
        session,
        mode,
        crate::bridge::composer::picker_open_signal(),
        crate::bridge::composer::highlight_signal(),
        crate::bridge::composer::dismissed_signal(),
        crate::bridge::composer::input_ref(),
        crate::bridge::composer::notice_signal(),
    );
}

use prompts::{permission_bar, read_only_card};
use suggestions::{
    SKILL_RESULT_LIMIT, SUGGESTION_GROUP_HEIGHT, Suggestion, SuggestionGroup, apply_add_suggestion,
    apply_selected_suggestion, command_suggestions, composer_catalog_snapshot, skill_suggestions,
    suggestion_group_heading, suggestion_items,
};
fn active_workspace_path(store: Store) -> PathBuf {
    store
        .active_workspace()
        .map(|workspace| PathBuf::from(workspace.path.get_untracked().as_ref()))
        .unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
fn submit_with_signals(
    store: Store,
    session: SessionModel,
    mode: Option<SendMode>,
    config_open: Signal<bool>,
    highlight: Signal<usize>,
    dismissed: Signal<bool>,
    input_ref: ElementRef,
    notice: Signal<Option<String>>,
) {
    let draft_sig = session.draft;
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
                submit_draft_with_mode(store, session, notice, mode);
                return;
            }
            apply_selected_suggestion(session.draft, provider, selected, &trigger, input_ref);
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
    submit_draft_with_mode(store, session, notice, mode);
}

fn submit_draft_with_mode(
    store: Store,
    session: SessionModel,
    notice: Signal<Option<String>>,
    mode: Option<SendMode>,
) {
    store.voice_control().stop_internal();
    // Optimistic clearing swaps Send for Stop. The RPC must outlive that button,
    // but a session switch before the first poll must not send someone else's draft.
    store.owner_handle().run(|| {
        spawn(async move {
            if store.active_session() != Some(session) {
                return;
            }
            let outcome = store.send_composer_with(mode).await;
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

/// Input area with attachments, the controlled input, suggestion menu and
/// file drop handling, mounted inside the TSX composer card.
pub fn composer_input_area(
    store: Store,
    session: SessionModel,
    children: Children,
) -> impl IntoElement {
    cleanup(move || store.flush_draft_sync(session.id));
    effect(move || {
        let _ = session.draft.get();
        store.sync_draft_title(session.id);
    });
    let notice = crate::bridge::composer::notice_signal();
    let draft_sig = session.draft;
    let height = signal(px(0.0));
    let highlight = crate::bridge::composer::highlight_signal();
    let dismissed = crate::bridge::composer::dismissed_signal();
    let drag_active = signal(false);
    let input_ref = crate::bridge::composer::input_ref();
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
    on_key_with(
        "mod+enter",
        KeyOptions {
            when: When::Always,
            for_focus: true,
            over_focused: OverFocused::Always,
            ..Default::default()
        },
        move |_| {
            if session.meta.with(|meta| meta.status) == SessionStatus::Idle
                || session.draft.with(ComposerDraft::is_empty)
            {
                return;
            }
            let mode = match store.follow_up_behavior_signal().get_untracked() {
                FollowUpBehavior::Queue => SendMode::Steer,
                FollowUpBehavior::Steer => SendMode::Queue,
            };
            submit_draft_with_mode(store, session, notice, Some(mode));
        },
    );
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
                                .placeholder(move || crate::bridge::composer::placeholder(store))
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
                                    submit_with_signals(
                                        store,
                                        session,
                                        None,
                                        crate::bridge::composer::picker_open_signal(),
                                        highlight,
                                        dismissed,
                                        input_ref,
                                        notice,
                                    );
                                }),
                        ),
                ),
        )
        .child(children)
        .child(trigger_menu(
            store, session, draft_sig, highlight, dismissed, input_ref, card_ref,
        ))
}
