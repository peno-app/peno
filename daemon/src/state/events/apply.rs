//! Applying reducer changes to timeline signals and reducer helpers.

use super::super::helpers::now_unix_millis;
use super::super::*;

impl Store {
    pub(in crate::state) fn push_notice(
        &self,
        session_id: SessionId,
        model: SessionModel,
        text: String,
        tone: NoticeTone,
    ) {
        let changes = self.inner.with(|i| {
            i.runtime
                .get_mut(&session_id)
                .map(|rt| rt.reducer.apply(AgentEvent::Notice { text, tone }))
                .unwrap_or_default()
        });
        self.apply_changes(model, changes);
    }

    pub(in crate::state) fn apply_to_reducer(
        &self,
        session_id: SessionId,
        event: AgentEvent,
    ) -> Vec<Change> {
        let event = match event {
            AgentEvent::UserMessage { text, attachments }
                if self
                    .session_model(session_id)
                    .is_some_and(|model| model.meta.get_untracked().bot_id.is_some()) =>
            {
                AgentEvent::UserMessage {
                    text: strip_bot_preamble(&text),
                    attachments,
                }
            }
            other => other,
        };
        self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return Vec::new();
            };
            rt.reducer.apply(event)
        })
    }

    pub(in crate::state) fn apply_changes(&self, model: SessionModel, changes: Vec<Change>) {
        let owner = self.owner;
        apply_changes(owner, model, changes, || self.next_item_key());
    }
}

fn apply_changes(
    owner: Owner,
    model: SessionModel,
    changes: Vec<Change>,
    mut next_key: impl FnMut() -> u64,
) {
    let refresh_active_output = changes
        .iter()
        .any(|change| !matches!(change, Change::AppendText { .. }));
    for change in changes {
        match change {
            Change::Append(item) => {
                let id = item.id();
                let key = next_key();
                let open = matches!(
                    &item,
                    Item::Tool { tool, .. }
                        if !tool.images.is_empty() && tool.status != ToolStatus::Failed
                );
                let started_at = Instant::now();
                let created_at_ms = item.created_at_ms().or_else(|| {
                    matches!(&item, Item::User { .. } | Item::Assistant { .. })
                        .then(now_unix_millis)
                });
                let data = ItemData::from_item(item);
                let preview = crate::state::item_preview(&data);
                let slot = owner.run(|| ItemSlot {
                    key,
                    id,
                    data: signal(data),
                    open: signal(open),
                    fold: signal(None),
                    started_at: Some(started_at),
                    finished_at: signal(None),
                    created_at_ms,
                });
                model.items.update(|list| list.push(slot));
                if let Some(preview) = preview {
                    set_preview(model, preview);
                }
            }
            Change::AppendText { id, text } => {
                if let Some(slot) = slot_for(model, id) {
                    slot.data.update(|data| match data {
                        ItemData::Assistant { text: existing, .. }
                        | ItemData::Thinking { text: existing, .. } => existing.push_str(&text),
                        _ => {}
                    });
                }
            }
            Change::FinalizeText { id, text } => {
                if let Some(slot) = slot_for(model, id) {
                    slot.data.update(|data| match data {
                        ItemData::Assistant {
                            text: existing,
                            streaming,
                        } => {
                            *existing = text;
                            *streaming = false;
                        }
                        ItemData::Thinking {
                            text: existing,
                            streaming,
                            started_at,
                            duration_ms,
                        } => {
                            *existing = text;
                            *streaming = false;
                            if let Some(start) = started_at.take() {
                                *duration_ms = Some(start.elapsed().as_millis() as u64);
                            }
                        }
                        _ => {}
                    });
                    mark_finished(slot);
                    if let Some(preview) = slot.data.with_untracked(crate::state::item_preview) {
                        set_preview(model, preview);
                    }
                }
            }
            Change::StopStreaming { id } => {
                if let Some(slot) = slot_for(model, id) {
                    slot.data.update(|data| match data {
                        ItemData::Assistant { streaming, .. } => *streaming = false,
                        ItemData::Thinking {
                            streaming,
                            started_at,
                            duration_ms,
                            ..
                        } => {
                            *streaming = false;
                            if let Some(start) = started_at.take() {
                                *duration_ms = Some(start.elapsed().as_millis() as u64);
                            }
                        }
                        _ => {}
                    });
                    mark_finished(slot);
                }
            }
            Change::Tool {
                id,
                status,
                result,
                images,
                is_error,
            } => {
                if let Some(slot) = slot_for(model, id) {
                    let has_images = images.as_ref().is_some_and(|images| !images.is_empty());
                    slot.data.update(|data| {
                        if let ItemData::Tool(tool) = data {
                            tool.status = status;
                            if let Some(result) = result {
                                tool.result = Some(result);
                            }
                            if let Some(images) = images {
                                tool.images = images;
                            }
                            tool.is_error = is_error;
                        }
                    });
                    if has_images && status != ToolStatus::Failed && !slot.open.get_untracked() {
                        slot.open.set(true);
                    }
                    if status.is_terminal() {
                        mark_finished(slot);
                    }
                }
            }
        }
    }
    if refresh_active_output {
        let active = model.items.with_untracked(|slots| {
            slots.iter().rev().any(|slot| {
                slot.data.with_untracked(|data| match data {
                    ItemData::Assistant {
                        streaming: true, ..
                    }
                    | ItemData::Thinking {
                        streaming: true, ..
                    } => true,
                    ItemData::Tool(tool) => matches!(
                        tool.status,
                        ToolStatus::Running | ToolStatus::AwaitingPermission
                    ),
                    _ => false,
                })
            })
        });
        if model.active_output.with_untracked(|current| *current) != active {
            model.active_output.set(active);
        }
    }
}

/// Record when a live step reached its terminal state (kept across copies via signal).
fn set_preview(model: SessionModel, preview: String) {
    if model
        .meta
        .with_untracked(|meta| meta.last_message_preview.as_deref() == Some(preview.as_str()))
    {
        return;
    }
    model
        .meta
        .update(|meta| meta.last_message_preview = Some(preview));
}

fn mark_finished(slot: ItemSlot) {
    if slot
        .finished_at
        .with_untracked(|finished| finished.is_none())
    {
        slot.finished_at.set(Some(Instant::now()));
    }
}

fn slot_for(model: SessionModel, id: u64) -> Option<ItemSlot> {
    model
        .items
        .with_untracked(|list| list.get(id.saturating_sub(1) as usize).copied())
}
