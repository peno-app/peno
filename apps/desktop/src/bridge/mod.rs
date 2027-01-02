//! The seam between the TSX screens and the Rust client state.
//!
//! Each feature has one module here: a `state()` memo that TSX reads, and the
//! commands that change it. Rust owns every value; TSX never keeps a copy.

mod about;
mod agents;
mod automations;
mod chat;
pub(crate) mod composer;
mod composer_status;
mod editors;
mod models;
mod overlays;
mod remote;
mod rename;
mod session_picker;
mod settings;
mod shell;
mod sidebar;
mod usage;
mod workspace_settings;

use nsh_core::element::{Registry, create_root, global};
use nsh_core::prelude::*;

use crate::state::Store;

pub(crate) fn register(registry: &mut Registry) {
    registry
        .module::<about::About>()
        .module::<agents::Agents>()
        .module::<chat::Chat>()
        .module::<composer::Composer>()
        .module::<composer_status::ComposerStatus>()
        .module::<automations::Automations>()
        .module::<editors::Editors>()
        .module::<models::Models>()
        .module::<overlays::Overlays>()
        .module::<remote::Remote>()
        .module::<rename::Rename>()
        .module::<session_picker::SessionPicker>()
        .module::<settings::Settings>()
        .module::<shell::MainShell>()
        .module::<sidebar::Sidebar>()
        .module::<usage::Usage>()
        .module::<workspace_settings::WorkspaceSettings>();
}

/// The one client store of this surface, shared by TSX modules and the Rust
/// components not yet ported. It lives in its own root so no screen owns it.
pub(crate) fn store() -> Store {
    let slot = global::<Option<Store>>();
    if let Some(store) = slot.get_untracked() {
        return store;
    }
    let (_, store) = create_root(|| {
        effect(crate::ui::theme::ensure_installed);
        let store = Store::new();
        shell::install_hooks(store);
        store
    });
    slot.set(Some(store));
    store
}
