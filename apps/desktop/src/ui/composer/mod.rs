//! Bottom composer: permission approval bar, input card, agent/model
//! selectors, send/stop controls and the workspace status strip (workspace
//! name and Git branch on the left, context usage on the right).

pub(crate) mod suggestions;
pub(crate) mod voice;

use crate::bridge::store;

use nsh_core::prelude::*;

use crate::agent::provider::ProviderKind;
use crate::i18n::tr;
use crate::state::composer::{
    self as draft_model, ComposerDraft, LOCAL_COMMANDS, Trigger, TriggerKind,
};
use crate::state::skills;
use crate::state::{SendMode, SessionModel, Store};

// Inline 14px stroke icons (lucide-style, `currentColor` follows the theme).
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
