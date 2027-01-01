//! Bottom composer: permission approval bar, input card, agent/model
//! selectors, send/stop controls and the workspace status strip (workspace
//! name and Git branch on the left, context usage on the right).

mod status;
pub(crate) mod suggestions;
pub(crate) mod voice;

use status::status_strip;

use crate::bridge::store;

use std::time::Duration;

use nsh_base::theme;
use nsh_base::tooltip;
use nsh_base::{PopoverEvent, button, popover};
use nsh_core::element::{ImageSrc, input, svg};
use nsh_core::prelude::*;

use crate::agent::provider::ProviderKind;
use crate::i18n::{chinese, tr};
use crate::state::composer::{
    self as draft_model, ComposerDraft, LOCAL_COMMANDS, Trigger, TriggerKind,
};
use crate::state::skills;
use crate::state::{
    BranchBlocker, BranchChoices, BranchRow, BranchSwitchError, BranchTarget, GitCheckout,
    GitOperation, SendMode, SessionMeta, SessionModel, SessionStats, Store, WorkspaceModel,
    WorktreeStatus, branch_choices,
};
use crate::ui::controls::{
    Button, ControlSize, IconButton, IconButtonTone, RowButton, control_icon,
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
pub(super) const PLUS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/><path d="M12 5v14"/></svg>"#;

const BOLT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><path d="M14 2 4 14h7l-1 8 10-12h-7Z"/></svg>"#;
const SEARCH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="10.5" cy="10.5" r="7.5"/><path d="m16 16 5 5"/></svg>"#;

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
        crate::bridge::composer::notice_signal(),
    );
}

use suggestions::{Suggestion, apply_selected_suggestion, suggestion_items};
#[allow(clippy::too_many_arguments)]
fn submit_with_signals(
    store: Store,
    session: SessionModel,
    mode: Option<SendMode>,
    config_open: Signal<bool>,
    highlight: Signal<usize>,
    dismissed: Signal<bool>,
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
                    store.request_composer_focus(0);
                    return;
                }
                submit_draft_with_mode(store, session, notice, mode);
                return;
            }
            apply_selected_suggestion(session.draft, provider, selected, &trigger);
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
        store.request_composer_focus(0);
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
            notice.try_set(crate::bridge::composer::outcome_notice(&outcome));
        });
    });
}
