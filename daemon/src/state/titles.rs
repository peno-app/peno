//! Session titles: manual renames, generated titles and refinement.

use super::helpers::now_unix_millis;
use super::*;

impl Store {
    /// Rename a session from the sidebar. The user title is persisted in
    /// `state.json` and locks out all automatic title updates.
    pub fn rename_session(&self, workspace: WorkspaceModel, id: SessionId, title: String) {
        let title = title.trim().to_owned();
        if title.is_empty() {
            return;
        }
        let Some(entry) = workspace
            .sessions
            .with_untracked(|list| list.iter().copied().find(|entry| entry.id == id))
        else {
            return;
        };
        let unchanged = entry
            .model
            .meta
            .with_untracked(|meta| meta.title == title && meta.title_source == TitleSource::User);
        if unchanged {
            return;
        }
        self.inner.with(|i| {
            if let Some(rt) = i.runtime.get_mut(&id) {
                rt.title_request = rt.title_request.wrapping_add(1);
            }
        });
        entry.model.title_pending.set(false);
        entry.model.meta.update(|meta| {
            meta.title = title;
            meta.title_source = TitleSource::User;
            meta.title_stage = TitleStage::Refined;
            meta.draft = false;
            meta.updated_at = now_unix_millis();
        });
        self.save_state();
    }

    /// Ask the session's provider for a fresh title using the recent
    /// conversation. Explicit user action; never triggered by sending a
    /// message (automatic refinement is controlled by `auto_title_summary`).
    pub fn regenerate_session_title(&self, workspace: WorkspaceModel, id: SessionId) -> bool {
        let Some(entry) = workspace
            .sessions
            .with_untracked(|list| list.iter().copied().find(|entry| entry.id == id))
        else {
            return false;
        };
        let model = entry.model;
        if model.title_pending.get_untracked() {
            return false;
        }
        let Some((opening, recent)) = model
            .items
            .with_untracked(|slots| collect_title_material(slots))
        else {
            return false;
        };
        self.start_title_generation(id, model, opening, recent, false)
    }

    /// After a completed turn, refine a seed title once if the user opted in.
    pub(super) fn maybe_refine_title_after_turn(&self, id: SessionId, model: SessionModel) {
        if !self.auto_title_summary_signal().get_untracked() {
            return;
        }
        if model.title_pending.get_untracked() {
            return;
        }
        let meta = model.meta.get_untracked();
        if meta.title_source != TitleSource::Auto || meta.title_stage != TitleStage::Seed {
            return;
        }
        let Some((opening, recent)) = model
            .items
            .with_untracked(|slots| collect_title_material(slots))
        else {
            return;
        };
        let _ = self.start_title_generation(id, model, opening, recent, true);
    }

    fn start_title_generation(
        &self,
        id: SessionId,
        model: SessionModel,
        opening: Option<String>,
        recent: String,
        automatic: bool,
    ) -> bool {
        if model.title_pending.get_untracked() {
            return false;
        }
        let previous_title = model.meta.with_untracked(|meta| meta.title.clone());
        let title_model = model
            .models
            .with_untracked(|models| crate::agent::title::pick_light_model(models));
        let Some((kind, cwd, token)) = self.inner.with(|i| {
            let rt = i.runtime.get_mut(&id)?;
            if rt.model.title_pending.get_untracked() {
                return None;
            }
            rt.title_request = rt.title_request.wrapping_add(1);
            Some((rt.provider.kind(), rt.cwd.clone(), rt.title_request))
        }) else {
            return false;
        };
        let system = crate::agent::title::title_system_prompt();
        let user = crate::agent::title::build_regenerate_user_prompt(
            &previous_title,
            opening.as_deref(),
            &recent,
        );
        model.title_pending.set(true);
        let store = *self;
        let proxy = self.proxy_config();
        // Attach the task to the root owner: the menu that starts a manual
        // regeneration unmounts immediately, and a turn host may end too.
        self.owner.run(|| {
            spawn(async move {
                let handle = background(async move {
                    crate::agent::title::generate_title_once(
                        kind,
                        &cwd,
                        title_model.as_ref(),
                        &system,
                        &user,
                        proxy.as_ref(),
                    )
                    .await
                });
                let result = match handle.await {
                    Ok(result) => result,
                    Err(_) => Err("title generation task failed".to_owned()),
                };
                store.apply_title_result(id, token, result, automatic);
            });
        });
        true
    }

    fn apply_title_result(
        &self,
        id: SessionId,
        token: u64,
        result: Result<String, String>,
        automatic: bool,
    ) {
        let current = self
            .inner
            .with(|i| i.runtime.get(&id).map(|rt| rt.title_request));
        if current != Some(token) {
            return;
        }
        let Some(model) = self.session_model(id) else {
            return;
        };
        model.title_pending.set(false);
        match result {
            Ok(title) => {
                model.meta.update(|meta| {
                    meta.title = title;
                    meta.title_source = TitleSource::Auto;
                    meta.title_stage = TitleStage::Refined;
                });
                self.save_state();
            }
            Err(error) => {
                if automatic {
                    // One automatic attempt per session: keep the seed title
                    // and mark it refined so future turns do not retry.
                    log::warn!("Automatic title refinement failed for session {id}: {error}");
                    model
                        .meta
                        .update(|meta| meta.title_stage = TitleStage::Refined);
                    self.save_state();
                } else {
                    log::warn!("Title regeneration failed for session {id}: {error}");
                    self.push_notice(
                        id,
                        model,
                        tr(
                            "Couldn't regenerate the title. Kept the current title.",
                            "未能重新生成标题，已保留原标题。",
                        ),
                        NoticeTone::Warning,
                    );
                }
            }
        }
    }
}

const TITLE_OPENING_CHARS: usize = 300;

const TITLE_USER_CHARS: usize = 300;

const TITLE_ASSISTANT_CHARS: usize = 400;

const TITLE_RECENT_MESSAGES: usize = 8;

const TITLE_CONTEXT_CHARS: usize = 3000;

/// Recent conversation material for a manual title regeneration:
/// `(opening, recent)` where `opening` is only set when the first user
/// message has fallen out of the recent window.
fn collect_title_material(slots: &[ItemSlot]) -> Option<(Option<String>, String)> {
    let mut messages: Vec<(&'static str, String)> = Vec::new();
    let mut opening: Option<String> = None;
    for slot in slots {
        match slot.data.get_untracked() {
            ItemData::User { text, attachments } => {
                let clean_text = text.trim();
                let attachment_names: Vec<&str> = attachments
                    .iter()
                    .map(|attachment| attachment.name.as_str())
                    .collect();
                let mut content = clean_text.to_owned();
                if !attachment_names.is_empty() {
                    let names = attachment_names.join(", ");
                    if content.is_empty() {
                        content = format!("[Attachments: {names}]");
                    } else {
                        content.push_str(&format!("\n[Attachments: {names}]"));
                    }
                }
                if content.trim().is_empty() {
                    continue;
                }
                if opening.is_none() {
                    opening = Some(if clean_text.is_empty() {
                        format!("[Attachments: {}]", attachment_names.join(", "))
                    } else {
                        clean_text.chars().take(TITLE_OPENING_CHARS).collect()
                    });
                }
                messages.push(("User", content.chars().take(TITLE_USER_CHARS).collect()));
            }
            ItemData::Assistant { text, streaming } => {
                let clean_text = text.trim();
                if streaming || clean_text.is_empty() {
                    continue;
                }
                messages.push((
                    "Assistant",
                    clean_text.chars().take(TITLE_ASSISTANT_CHARS).collect(),
                ));
            }
            _ => {}
        }
    }
    if messages.is_empty() {
        return None;
    }
    let start = messages.len().saturating_sub(TITLE_RECENT_MESSAGES);
    let recent = messages[start..]
        .iter()
        .map(|(role, text)| format!("{role}: {text}"))
        .collect::<Vec<_>>()
        .join("\n");
    let recent = tail_chars(&recent, TITLE_CONTEXT_CHARS);
    let opening = if start == 0 { None } else { opening };
    Some((opening, recent))
}

fn tail_chars(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        text.to_owned()
    } else {
        text.chars().skip(count - max).collect()
    }
}

/// Title for a history timeline without a saved title: derive it from the
/// first user message with the same rules as a live session.
pub(super) fn items_title(slots: &[ItemSlot]) -> Option<String> {
    for slot in slots {
        let data = slot.data.get_untracked();
        if let ItemData::User { text, attachments } = data {
            if let Some(title) = seed_title(&text, TITLE_MAX_CHARS) {
                return Some(title);
            }
            if let Some(title) = attachments
                .iter()
                .find_map(|attachment| seed_title(&attachment.name, TITLE_MAX_CHARS))
            {
                return Some(title);
            }
            if let Some(line) = text.lines().map(str::trim).find(|line| !line.is_empty()) {
                return Some(truncate_chars(line, TITLE_MAX_CHARS));
            }
        }
    }
    None
}

pub(super) fn session_title(claude_id: &str) -> String {
    let short: String = claude_id.chars().take(8).collect();
    format!("{} {short}", tr("Session", "会话"))
}
