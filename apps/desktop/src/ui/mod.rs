//! UI: custom title bar + sidebar + main pane (message list / composer / approval bar).

mod bot_avatars;
pub(crate) mod chat;
pub(crate) mod composer;
mod format;
pub(crate) mod menu;
pub(crate) mod sidebar;
pub(crate) mod theme;
pub use theme::brand_tokens;

use nsh_core::element::{create_root, global};
use nsh_core::prelude::*;

use crate::agent::provider::ProviderKind;
use crate::state::Store;
pub(crate) use bot_avatars::avatar_markup;
pub(crate) use chat::welcome::folder_artwork;
use sidebar::Navigation;
pub(crate) use sidebar::{
    Directory, builtin_icon_info, format_relative_time, workspace_display_name,
    workspace_folder_name,
};

#[allow(dead_code)]
const FOLDER_PLUS_ICON: &str = nsh_icon_lucide::Lucide::FolderPlus.data_uri();

/// State the sidebar and the panes share. It lives in its own root, like the
/// store, so no single component owns it.
#[derive(Clone, Copy)]
struct Chrome {
    navigation: Navigation,
    /// The directory pane beside the rail is hidden.
    folded: Signal<bool>,
    share: crate::remote::Share,
}

/// The automation picked in the sidebar; `None` shows all.
pub(crate) fn automation_filter(
    store: Store,
) -> nsh_core::element::LinkedSignal<Option<crate::state::AutomationId>> {
    chrome(store).navigation.automation
}

/// The phone pairing state, shared with the Remote page.
pub(crate) fn remote_share(store: Store) -> crate::remote::Share {
    chrome(store).share
}

/// Which page the navigation rail highlights; `None` is the Remote page.
pub(crate) fn rail_directory(store: Store) -> nsh_core::element::Memo<Option<Directory>> {
    chrome(store).navigation.directory
}

/// Whether the directory pane is hidden.
pub(crate) fn directory_folded(store: Store) -> Signal<bool> {
    chrome(store).folded
}

/// The usage provider picked in the sidebar; `None` shows all.
pub(crate) fn provider_filter(
    store: Store,
) -> nsh_core::element::LinkedSignal<Option<ProviderKind>> {
    chrome(store).navigation.provider
}

fn chrome(store: Store) -> Chrome {
    let slot = global::<Option<Chrome>>();
    if let Some(chrome) = slot.get_untracked() {
        return chrome;
    }
    let (_, chrome) = create_root(|| {
        let share = crate::remote::Share::new(store);
        share.auto_resume(store);
        Chrome {
            navigation: Navigation::new(store),
            folded: signal(false),
            share,
        }
    });
    slot.set(Some(chrome));
    chrome
}
