use super::*;
use std::collections::BTreeMap;

fn merge_messages(older: Vec<Message>, newer: Vec<Message>) -> Vec<Message> {
    let mut merged = BTreeMap::new();
    for message in older.into_iter().chain(newer) {
        merged.insert(message_id(&message), message);
    }
    merged.into_values().collect()
}

// History previews can arrive later. Never reuse a reply from a different revision.
fn fill_previews(
    rows: &mut [Session],
    previous: &[Session],
    current: Option<&Session>,
    messages: &[Message],
) {
    // Directory updates include every group; avoid scanning all previous rows per miss.
    let previews: HashMap<_, _> = previous
        .iter()
        .filter(|row| row.last_message.is_some())
        .map(|row| (row.id, row))
        .collect();
    for row in rows {
        if row
            .last_message
            .as_ref()
            .is_some_and(|s| !s.trim().is_empty())
        {
            continue;
        }
        row.last_message = None;
        let same_revision = |other: &Session| {
            other.id == row.id
                && other.agent == row.agent
                && other.updated_at_ms == row.updated_at_ms
        };
        if current.is_some_and(same_revision) {
            row.last_message = messages.iter().rev().find_map(|message| match message {
                Message::User { text, .. } | Message::Assistant { text, .. } => {
                    peno_chat_presentation::message_preview(text)
                }
                _ => None,
            });
        } else if row.updated_at_ms.is_some_and(|time| time > 0) {
            row.last_message = previews
                .get(&row.id)
                .filter(|old| same_revision(old))
                .and_then(|old| old.last_message.clone());
        }
    }
}

// Single source of truth for per-view fields cleared by `Chat::reset_view` when
// switching desktops or sessions. Connection/identity state (`phase`, `saved`,
// `devices`, `routes` non-conversation entries, etc.) is intentionally preserved
// or handled by the dedicated helpers below. When adding resettable view state,
// add it here and update `VIEW_RESET_FIELD_NAMES` expectations in `tests`.
macro_rules! view_reset_fields {
    (@apply $chat:ident signal $field:ident $reset:expr) => {
        $chat.$field.set($reset);
    };
    (@apply $chat:ident stored $field:ident $reset:expr) => {
        $chat.$field.replace($reset);
    };
    ($($kind:ident $field:ident => $reset:expr),* $(,)?) => {
        impl Chat {
            fn reset_view_fields(self) {
                $( view_reset_fields!(@apply self $kind $field $reset); )*
            }

            #[cfg(test)]
            const VIEW_RESET_FIELD_NAMES: &'static [&'static str] = &[
                $( stringify!($field) ),*
            ];
        }
    };
}

view_reset_fields! {
    signal quotas => Vec::new(),
    signal usage_sheet => None,
    signal relay_push => None,
    signal registered => false,
    signal query => None,
    stored workspace_state_initialized => false,
    signal workspace_expanded => HashSet::new(),
    signal workspace_settings => None,
    signal new_session_workspace => None,
    signal options_page => OptionsPage::Home,
    stored preserve_draft_on_open => false,
    signal current => None,
    signal messages => Vec::new(),
    signal directory_from_cache => false,
    signal messages_from_cache => false,
    signal expanded => Default::default(),
    signal interaction => None,
    signal capabilities => Capabilities::default(),
    signal has_more => false,
    signal loading_older => false,
    signal truncated => false,
    signal queued => Vec::new(),
    signal queue_paused => false,
    signal can_steer => false,
    signal steering_id => None,
    signal steer_interrupts => false,
    signal controls => empty_controls(),
    signal sheet_open => false,
    signal header_menu_open => false,
    signal attach_sheet_open => false,
    stored pending_open => None,
    stored opening_new => false,
    stored refresh => false,
    stored pending_pick => None,
    signal picking => false,
    signal composer_height => px(44.),
    signal opening_disclosure => false,
    signal follow_animated => false,
    signal draft => String::new(),
    signal picked_skill => None,
    stored drafts => HashMap::new(),
    signal attachments => Vec::new(),
    stored file_drafts => HashMap::new(),
    signal upload => None,
}

mod cache;
mod commands;
mod view;

#[cfg(test)]
mod tests;
